// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ask's lifecycle (gortyn/phase-6 P6-20, P6-21, P6-23; ADR 0034's
//! screenless tier): a seat's OWN sign request that only an allowance covers,
//! asked of the seat's human through `proxenos-approval`.
//!
//! **LIVE since gortyn/6.4c.** The door (`crate::agent`) calls
//! [`super::signing_verdict_asking`] for every local sign, with the held axis
//! (O2), the sheet's source (P6-24), its withdrawal watch and the sign as
//! forwarded (P6-2). Everything here is proved against the fake helper
//! (`ask_tests.rs`, and the door's `approval_tests.rs`).
//!
//! **The order** (the PRD's flow, steps 3–9; P6-20):
//!
//! ```text
//! classify ─ standing? ── sign, today's row (no queue, no sheet)
//!    │ needs approval (an allowance covers; axis `prompt`; a factor enrolled)
//!    ▼  enqueue: the deadline = now + timeout, over every wait below
//! the sandbox's line (H1) → its backoff (H2) → THE sheet permit (one, daemon-wide)
//!    │  (withdrawal, then the deadline, above each wait — a queued exit spends nothing)
//!    ▼
//! at the permit: withdrawal / deadline already due → a queued exit
//! the fresh standing-first classification (R2-Q01, R3-Q01) — standing allow:
//!    both permits released, no helper
//! the sheet's names from the daemon's records (P6-24) — reads only;
//!    withdrawal, then the deadline, above them — nothing spent
//! readiness (`ready`) — a fault spends nothing (review F1); the candidates
//!    in order, the next only after a fault (gortyn/7.3, P7-17; under a live
//!    `SELECTION`)
//! withdrawal / deadline again — nothing spent
//! the fresh spend-last call (Q04) — NEVER cancelled: withdrawal and deadline
//!    are retained and read after it; its own result first (R2-Q03)
//! the sheet's text finished for the SPENT allowance — synchronous
//! the request + the sheet — withdrawal, deadline, answer (Q03, one biased order)
//! the answer line: the point of no return — verify, recheck (R2-Q02), no await
//! ```
//!
//! **Every exit** drops the helper as the run ends (`kill_on_drop` dismisses
//! its sheet), then settles the sandbox's streak, then releases the sheet
//! permit and the line, and only then writes the row. The streak settles
//! before the line is released, so the sandbox's next ask never reads a stale
//! backoff. The helper is dropped before the sheet permit is released, and
//! both permits are released before the audit append, so no sheet waits on it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use proxenos_capabilities::AgentApproval;
use proxenos_grants::approval::{
    APPROVAL_NONCE_LEN, ApprovalRequest, EnrolledFactor, FactorFailure, FactorKind, SshSignApproval,
};
use proxenos_grants::{ApprovalSpend, DenyReason, SelfSeatSign, SelfSeatVerdict, Verdict};
use proxenos_kernel::GrantPlane;
use proxenos_types::SandboxId;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use super::{ApprovalFields, now_unix};
use crate::approval::enrollment::{self, Enrollment};
use crate::approval::runner::{self, Answer, Readiness, SheetText};
use crate::approval::sheet::{SheetDraft, SheetSources};
use crate::approval::{Helpers, Settings};

/// The backoff's cap: `timeout × 2^4` = 16 × the timeout (H2).
const BACKOFF_CAP_DOUBLINGS: u32 = 4;

/// The most a pending sign reads of what the client sends behind it: one
/// maximal frame and its length word. Past it the door stops reading, as it
/// does today for every verdict, and the client's writes wait in its socket.
pub(crate) const SIDE_BUFFER_CAP: usize = proxenos_ssh_agent_broker::MAX_FRAME_LEN + 4;

/// The daemon-wide approval state: THE sheet permit, the helper, where the
/// enrolled factors are, and the effective timeout. One per daemon run, on
/// the `AgentBroker` (gortyn/6.4c).
#[derive(Debug)]
pub(crate) struct Approvals {
    /// ONE sheet daemon-wide (decision 5). FIFO-fair; only the head of each
    /// sandbox's line ever waits on it, so its queue is round-robin across
    /// sandboxes (H1).
    sheet: Arc<Semaphore>,
    /// Each factor kind's helper beside proxd's resolved executable, resolved
    /// ONCE at startup (`runner::resolve_helpers`): both macOS kinds (one
    /// binary, `proxenos-approval`; gortyn/7.2b), Linux's YubiKey kind
    /// (`proxenos-factor`; gortyn/7.2a), none on Windows. None at all is no
    /// factor: the enrollment is never read. A factor whose kind has no
    /// helper here is read and dropped (gortyn/7.1).
    helpers: Helpers,
    /// `<state_dir>/approval/factors`, read per ask so a re-enroll needs no
    /// restart.
    factors_dir: PathBuf,
    /// `[approval] prefer_factor`: the kind tried first (decision 16).
    prefer_factor: Option<FactorKind>,
    /// Whether the ask routes the ordered selection (gortyn/7.3) or keeps
    /// the first enrolled factor ([`SELECTION`] in production).
    selection: Selection,
    /// The daemon's own uid: the only owner an enrollment is trusted from.
    uid: u32,
    /// The entries the last per-ask read refused, each with its reason: a
    /// refusal is logged when it first appears, not at every read
    /// ([`Self::enrolled`]; gortyn/7 secreview S10).
    refused: Mutex<Vec<(PathBuf, enrollment::Rejected)>>,
    /// The effective `[approval] timeout_secs` — every ask's bound, and the
    /// value its row carries.
    timeout_secs: u32,
    /// The length of one "second" of the timeout and the backoff. One second
    /// in production; the tables shrink it so a 15 s timeout runs in
    /// milliseconds while the rows keep the configured values.
    second: Duration,
}

impl Approvals {
    pub(crate) fn new(settings: &Settings, helpers: Helpers, state_dir: &Path, uid: u32) -> Self {
        Self {
            sheet: Arc::new(Semaphore::new(1)),
            helpers,
            factors_dir: enrollment::factors_dir(state_dir),
            prefer_factor: settings.prefer_factor,
            selection: SELECTION,
            uid,
            refused: Mutex::default(),
            timeout_secs: settings.timeout_secs,
            second: Duration::from_secs(1),
        }
    }

    /// The rigs' approvals. `helper` is the Touch ID kind's (every phase-6
    /// rig's puppet), or none.
    #[cfg(test)]
    pub(crate) fn scaled(
        timeout_secs: u32,
        helper: Option<PathBuf>,
        factors_dir: PathBuf,
        uid: u32,
        second: Duration,
    ) -> Self {
        Self {
            sheet: Arc::new(Semaphore::new(1)),
            helpers: helper.map_or_else(Helpers::default, |path| {
                Helpers::only(FactorKind::MacosSecureEnclave, path)
            }),
            factors_dir,
            prefer_factor: None,
            selection: Selection::Live,
            uid,
            refused: Mutex::default(),
            timeout_secs,
            second,
        }
    }

    /// Hold the sheet permit, as an ask under it would.
    #[cfg(test)]
    pub(crate) async fn hold_sheet(&self) -> OwnedSemaphorePermit {
        self.sheet
            .clone()
            .acquire_owned()
            .await
            .expect(NEVER_CLOSED)
    }

    /// The rigs' approvals with these helpers and this preference (P7-19).
    #[cfg(test)]
    pub(crate) fn with_factors(mut self, helpers: Helpers, prefer: Option<FactorKind>) -> Self {
        self.helpers = helpers;
        self.prefer_factor = prefer;
        self
    }

    /// The rigs' approvals under `selection` — the production value is
    /// [`SELECTION`], pinned by its own test.
    #[cfg(test)]
    pub(crate) fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    fn timeout(&self) -> Duration {
        self.second * self.timeout_secs
    }

    /// The factors one ask tries, in order, from the ONE enrollment read the
    /// ask made (never re-read between tries: a file written mid-ask is no
    /// candidate). Live: [`ordered`]. Dark (the rollback): the first by file
    /// name, alone.
    fn candidates<'a>(
        &self,
        enrolled: &'a [(Enrollment, &'a Path)],
    ) -> Vec<&'a (Enrollment, &'a Path)> {
        match self.selection {
            Selection::Dark => enrolled.first().into_iter().collect(),
            Selection::Live => ordered(enrolled, self.prefer_factor, |(e, _)| e.factor.kind),
        }
    }

    /// Whether a sandbox holding `axis` can ask on this seat: its axis is
    /// `prompt`, a helper exists, and a factor is enrolled — the same read an
    /// ask makes ([`Self::enrolled`]). The door's identities answer reads it
    /// for the pointer its comment carries (P6-7, O6), per request.
    pub(crate) async fn can_ask(&self, axis: AgentApproval) -> bool {
        !self.enrolled(axis).await.is_empty()
    }

    /// What this request may ask with: each usable factor paired with its
    /// kind's helper. The axis decides first: `deny` is no factor, whatever is
    /// enrolled (decision 7, "blocked, and it says so" — the entry then
    /// answers `prompt_unavailable`). No helper is no factor (a Windows
    /// seat). Otherwise the enrollment read, per ask, and HERE — the one place
    /// — a factor whose kind has no helper is dropped (gortyn/7.1, P7-3: a
    /// Linux seat with a stray format-1 file, or a Mac with a format-2 file
    /// before 7.2b's helper reads it, asks nothing); a read that could not
    /// run is no factor — fail-closed, never a sheet. An entry the read
    /// refuses is logged once, when it (or its reason) first appears.
    async fn enrolled(&self, axis: AgentApproval) -> Vec<(Enrollment, &Path)> {
        match axis {
            AgentApproval::Deny => return Vec::new(),
            AgentApproval::Prompt => {}
        }
        if self.helpers.is_empty() {
            return Vec::new();
        }
        let (dir, uid) = (self.factors_dir.clone(), self.uid);
        let Ok(read) =
            tokio::task::spawn_blocking(move || enrollment::read_enrolled(&dir, uid)).await
        else {
            return Vec::new();
        };
        // The startup line logs what is refused then (`approval::log_startup`),
        // but enrolling after startup is the primary flow, and a file refused
        // now otherwise surfaces only as `prompt_unavailable` (secreview S10).
        // Change-gated, not per read: this runs per sign request and per
        // identities request, before any backoff, so a WARN per read would be
        // sandbox-driven spam. The first read after startup repeats a refusal
        // the startup line already named, once.
        {
            let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
            for (path, why) in read.rejected.iter().filter(|r| !refused.contains(r)) {
                tracing::warn!(
                    target: "approval",
                    path = %path.display(),
                    reason = why.as_str(),
                    "an approval enrollment entry is not usable; asks skip it until it is fixed"
                );
            }
            *refused = read.rejected;
        }
        read.factors
            .into_iter()
            .filter_map(|e| {
                let helper = self.helpers.for_kind(e.factor.kind)?;
                Some((e, helper))
            })
            .collect()
    }
}

const NEVER_CLOSED: &str = "the approval semaphores are never closed";

/// Whether an ask routes the ordered selection and its fallback (gortyn/7.3,
/// P7-16, P7-17), or keeps phase-6's `enrolled.first()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Selection {
    /// One try, the first enrolled factor by file name; `prefer_factor` read
    /// and logged, not routed. Kept as the review's rollback: flipping back
    /// is S22's three edits in reverse — [`SELECTION`], this
    /// `expect(dead_code)` back onto `Live`, and the pin
    /// `the_production_selection_is_live_after_the_review`. Nothing else: the
    /// two-factor build and the startup line's test follow [`SELECTION`], so
    /// the rollback's own gate run pins `Dark`'s whole lifecycle.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the rollback value: only the rigs route it since gortyn/7.5 flipped `SELECTION`"
        )
    )]
    Dark,
    /// The ordered candidates, the next tried only after a failure before
    /// `ready`, inside the one deadline and the one sheet permit.
    Live,
}

/// THE switch the gortyn/phase-7 security review clears (decision 10): the
/// selection landed DARK — routed only by the rigs (`Approvals::scaled`) — and
/// gortyn/7.5 flipped this line to `Live` once the review's dispositions
/// landed. Pinned by `the_production_selection_is_live_after_the_review`.
pub(crate) const SELECTION: Selection = Selection::Live;

/// A factor kind's place in the default order: native first (decision 5,
/// Q13) — a native factor cannot be present by accident; a plugged-in token
/// can. Exhaustive, so a new kind is ranked deliberately, never by default.
fn native_rank(kind: FactorKind) -> u8 {
    match kind {
        FactorKind::MacosSecureEnclave => 0,
        FactorKind::YubikeyPiv => 1,
    }
}

/// The selection order (P7-16): `prefer` first, then native first, and within
/// a kind the input's order — `read_enrolled`'s file-name order. A stable
/// sort, so nothing else moves. Pure: its table and proptest read it alone.
pub(crate) fn ordered<T>(
    items: &[T],
    prefer: Option<FactorKind>,
    kind: impl Fn(&T) -> FactorKind,
) -> Vec<&T> {
    let mut out: Vec<&T> = items.iter().collect();
    out.sort_by_key(|item| {
        let k = kind(item);
        (Some(k) != prefer, native_rank(k))
    });
    out
}

/// `timeout × 2^(k−1)`, capped at 16 × the timeout (H2): the seconds a
/// sandbox's line stays closed after its `k`-th consecutive ask that held the
/// permit and ended without an approval. `k ≥ 1`.
pub(crate) fn backoff_secs(timeout_secs: u32, k: u32) -> u32 {
    let doublings = k.saturating_sub(1).min(BACKOFF_CAP_DOUBLINGS);
    timeout_secs.saturating_mul(1 << doublings)
}

/// What an ask's end does to its sandbox's streak (H2, Q10, R2-Q04).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreakStep {
    /// It held the permit and ended without an approval.
    Advance,
    /// A human approved — even if the authority then lapsed (R2-Q02).
    Reset,
    /// A queued exit (it never acted under the permit), or a standing allow
    /// (not a human's approval).
    Keep,
}

/// The streak after one step. Pure, so its table and its oracle proptest
/// read it without a clock.
pub(crate) fn next_streak(k: u32, step: StreakStep) -> u32 {
    match step {
        StreakStep::Advance => k.saturating_add(1),
        StreakStep::Reset => 0,
        StreakStep::Keep => k,
    }
}

/// One sandbox's line (H1) and backoff (H2). Created with the sandbox's door
/// (`AgentBroker::open`, once per sandbox) and shared by its connections, so
/// it lives exactly as long as the sandbox can ask — no daemon-wide map to
/// grow (Q1).
#[derive(Debug)]
pub(crate) struct SandboxLine {
    /// One place: the head of the line is the only ask of this sandbox that
    /// waits out the backoff or the sheet permit.
    line: Arc<Semaphore>,
    backoff: Mutex<Backoff>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Backoff {
    /// `k`: consecutive asks that held the permit and ended without an
    /// approval.
    streak: u32,
    /// When the line reopens, and the backoff (seconds) that closed it.
    closed: Option<(Instant, u32)>,
}

impl SandboxLine {
    pub(crate) fn new() -> Self {
        Self {
            line: Arc::new(Semaphore::new(1)),
            backoff: Mutex::new(Backoff::default()),
        }
    }

    fn state(&self) -> Backoff {
        *self.backoff.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When the line reopens, if a backoff is in force.
    fn reopens(&self) -> Option<Instant> {
        let now = Instant::now();
        self.state()
            .closed
            .map(|(until, _)| until)
            .filter(|until| *until > now)
    }

    /// The backoff in force now, in seconds — a queued timeout's
    /// `approval_backoff_secs`.
    fn in_force(&self) -> Option<u32> {
        let now = Instant::now();
        self.state()
            .closed
            .filter(|(until, _)| *until > now)
            .map(|(_, secs)| secs)
    }

    /// Settle one ask's end on the streak. Called while that ask still holds
    /// the line, so the next head reads the new backoff.
    fn settle(&self, step: StreakStep, approvals: &Approvals) {
        let mut backoff = self.backoff.lock().unwrap_or_else(PoisonError::into_inner);
        backoff.streak = next_streak(backoff.streak, step);
        match step {
            StreakStep::Keep => {}
            StreakStep::Reset => backoff.closed = None,
            StreakStep::Advance => {
                let secs = backoff_secs(approvals.timeout_secs, backoff.streak);
                backoff.closed = Some((Instant::now() + approvals.second * secs, secs));
            }
        }
    }

    /// `(k, the backoff in force)`, for the tables.
    #[cfg(test)]
    pub(crate) fn streak(&self) -> (u32, Option<u32>) {
        (self.state().streak, self.in_force())
    }

    /// Whether an ask of this sandbox holds the line (the head).
    #[cfg(test)]
    pub(crate) fn held(&self) -> bool {
        self.line.available_permits() == 0
    }

    /// A streak of `k` whose backoff has already elapsed — the state after
    /// `k` non-approvals and a wait, without the wait.
    #[cfg(test)]
    pub(crate) fn preload(&self, k: u32) {
        let mut backoff = self.backoff.lock().unwrap_or_else(PoisonError::into_inner);
        backoff.streak = k;
        backoff.closed = None;
    }
}

/// The complete sign request, as the door will forward it: the approved frame
/// IS the forwarded frame (P6-2). Owned — it crosses into the detached verdict
/// task — and the data zeroized on drop (the to-be-signed blob repeats the
/// session id).
pub(crate) struct ForwardedRequest {
    /// The requested key's wire blob.
    pub key_blob: Vec<u8>,
    /// The bytes to be signed.
    pub data: Zeroizing<Vec<u8>>,
    /// The request flags, as forwarded (RSA 2 and 4 both bound, P6-2).
    pub flags: u32,
}

/// Where an ask's sheet text comes from (P6-24).
pub(crate) enum SheetSource {
    /// The door's: the daemon's own records, read under the permit and
    /// finished with the allowance the spend chose ([`SheetSources`]).
    Records(Arc<SheetSources>),
    /// A fixed text — the lifecycle's own tables, which pin the order and
    /// the spend, not the words.
    #[cfg(test)]
    Fixed(SheetText),
    /// A fixed text whose resolution waits for `release` after signalling
    /// `entered` — the tables' seam on the draft's own await.
    #[cfg(test)]
    Held {
        text: SheetText,
        entered: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
    },
}

/// A sheet resolved under the permit, before its allowance is known.
enum Sheet {
    Draft(SheetDraft),
    #[cfg(test)]
    Fixed(SheetText),
}

impl Sheet {
    /// The text for the spent allowance — synchronous, between the spend and
    /// the sheet, where nothing awaits. `any_user` and `counted` come from
    /// the same `ApprovalSpend::Pending` that names `grant_id`: never a
    /// re-read.
    fn text(&self, grant_id: &str, any_user: bool, counted: bool) -> SheetText {
        match self {
            Self::Draft(draft) => draft.finish(grant_id, any_user, counted),
            #[cfg(test)]
            Self::Fixed(text) => text.clone(),
        }
    }
}

/// What the door hands one ask (gortyn/6.4c supplies each).
pub(crate) struct AskInputs {
    approvals: Arc<Approvals>,
    line: Arc<SandboxLine>,
    /// The tag-28 rung the door's ONE capability check judged (O2).
    axis: AgentApproval,
    /// Where the sheet's text comes from (P6-24): daemon-side records only.
    sheet: SheetSource,
    /// Cancelled when the ask must be withdrawn (O1): the caller went away —
    /// the door's EOF watch ([`watch_client`]) or its drop guard — or the seat
    /// is stopping (a child of `AgentBroker.shutdown`).
    withdraw: CancellationToken,
    request: ForwardedRequest,
    #[cfg(test)]
    hooks: Hooks,
}

/// The tables' two seams on Q03's order — test-only and synchronous: `sheet`
/// fires the instant before the sheet's `select!`, `answer` the instant the helper's
/// answer line is read. Without them the two orders they pin cannot be
/// staged: tokio learns a pipe's readiness only when its driver runs, so a
/// withdrawal and an answer never land at one poll by timing alone, and
/// nothing awaits after the answer.
/// `helper_drop` observes the ready helper's child destruction (SC-Q02),
/// so a pin can read the permits at the actual drop. It adds no await.
#[cfg(test)]
#[derive(Default)]
struct Hooks {
    sheet: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    answer: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    helper_drop: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

#[cfg(test)]
fn fire(hook: &Mutex<Option<Box<dyn FnOnce() + Send>>>) {
    let hook = hook.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(hook) = hook {
        hook();
    }
}

impl AskInputs {
    pub(crate) fn new(
        approvals: Arc<Approvals>,
        line: Arc<SandboxLine>,
        axis: AgentApproval,
        sheet: SheetSource,
        withdraw: CancellationToken,
        request: ForwardedRequest,
    ) -> Self {
        Self {
            approvals,
            line,
            axis,
            sheet,
            withdraw,
            request,
            #[cfg(test)]
            hooks: Hooks::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn on_sheet(self, hook: impl FnOnce() + Send + 'static) -> Self {
        *self
            .hooks
            .sheet
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
        self
    }

    #[cfg(test)]
    pub(crate) fn on_answer(self, hook: impl FnOnce() + Send + 'static) -> Self {
        *self
            .hooks
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
        self
    }

    #[cfg(test)]
    pub(crate) fn on_helper_drop(self, hook: impl FnOnce() + Send + 'static) -> Self {
        *self
            .hooks
            .helper_drop
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
        self
    }
}

/// How the verdict task records one self-seat request that came with
/// [`AskInputs`].
pub(super) struct Asked {
    pub verdict: Verdict,
    /// The allowed row's `counted`: a finite use was spent.
    pub spent: bool,
    /// The approval fields — `None` for a request that never became an ask.
    pub fields: Option<ApprovalFields>,
}

impl Asked {
    fn plain(verdict: Verdict, spent: bool) -> Self {
        Self {
            verdict,
            spent,
            fields: None,
        }
    }
}

/// The local door's self-seat verdict with the ask's inputs (P6-20, P6-23).
///
/// The classification comes first and is the ordinary standing-first entry:
/// a standing record signs, a refusal refuses, both with today's rows — no
/// queue, no sheet. Only `NeedsApproval` (an allowance covers, the axis is
/// `prompt`, a factor is enrolled) becomes an ask: at `on` through the line
/// and the sheet, at `audit` as the advisory would-be ask (O5).
pub(super) async fn decide(
    plane: &GrantPlane,
    sign: SelfSeatSign<'_>,
    now: u64,
    advisory: bool,
    sandbox: Option<SandboxId>,
    inputs: AskInputs,
) -> Asked {
    let enrolled = inputs.approvals.enrolled(inputs.axis).await;
    let factors: Vec<EnrolledFactor> = enrolled.iter().map(|(e, _)| e.factor.clone()).collect();
    match plane.self_seat_verify(&sign, &factors, now).await {
        SelfSeatVerdict::Standing { grant_id, counted } => {
            Asked::plain(Verdict::Allow { grant_id }, counted)
        }
        SelfSeatVerdict::Deny(denial) => Asked::plain(Verdict::Deny(denial.reason), false),
        SelfSeatVerdict::NeedsApproval if advisory => would_ask(plane, sign, &factors).await,
        SelfSeatVerdict::NeedsApproval => match sandbox {
            Some(sandbox) => {
                // Linux: the hard-core-limit-0 warning's second site (gortyn/7
                // Astra A1, operator ruling 2026-10-16). The startup line
                // (`approval::log_startup`) warns only for a YubiKey enrolled
                // by then, but enrolling after startup is the primary flow
                // (the per-ask read, `Approvals::enrolled`), so the first ask
                // that finds one at a hard limit of 0 warns, through the latch
                // the startup line shares: once per process across both. No
                // posture check: only `on` reaches this arm (`advisory` is
                // `audit`'s, and at `off` `verdict_task` evaluates nothing);
                // that `audit`'s would-be ask and an identities read stay
                // silent is pinned by `factor_sets::`
                // `an_audit_ask_and_an_identities_read_at_a_hard_core_limit_of_0_are_silent`.
                // `enrolled` pairs each factor with its kind's helper, so a
                // YubiKey in it is both enrolled and served. The latch is read
                // first: once it is spent, no ask pays for the getrlimit and
                // the scan (the narrowed review's F7).
                #[cfg(target_os = "linux")]
                if !crate::approval::core_limit_warned() {
                    let yubikey = enrolled
                        .iter()
                        .any(|(e, _)| e.factor.kind == FactorKind::YubikeyPiv);
                    crate::approval::warn_core_limit_once(
                        proxenos_kernel::EnforcePosture::On,
                        yubikey,
                        yubikey,
                        rustix::process::getrlimit(rustix::process::Resource::Core).maximum,
                    );
                }
                ask(plane, sign, sandbox, inputs).await
            }
            // No listener attributed it, so no sheet could name it: refused as
            // what it then is — this request cannot ask. The local door always
            // attributes (its sandbox is fixed at create).
            None => Asked::plain(Verdict::Deny(DenyReason::PromptUnavailable), false),
        },
    }
}

/// The `audit` posture's would-be ask (O5, P6-23): judged exactly as at `on`,
/// then the advisory spend runs HERE — no line, no backoff, no permit, no
/// helper — and the sign proceeds. It spends one use as an ask would.
async fn would_ask(
    plane: &GrantPlane,
    sign: SelfSeatSign<'_>,
    factors: &[EnrolledFactor],
) -> Asked {
    match plane.self_seat_spend(&sign, factors, now_unix()).await {
        // A standing record covers it after all: today's standing row.
        ApprovalSpend::Standing { grant_id, counted } => {
            Asked::plain(Verdict::Allow { grant_id }, counted)
        }
        ApprovalSpend::Pending {
            grant_id, counted, ..
        } => Asked {
            verdict: Verdict::Allow { grant_id },
            spent: counted,
            fields: Some(ApprovalFields {
                human_in_loop: Some(true),
                ..ApprovalFields::default()
            }),
        },
        ApprovalSpend::Deny(denial) => Asked {
            fields: Some(ApprovalFields {
                human_in_loop: denial.human_in_loop,
                counted: known_unspent(denial.reason),
                grant_id: denial.grant_id,
                ..ApprovalFields::default()
            }),
            verdict: Verdict::Deny(denial.reason),
            spent: false,
        },
    }
}

/// `counted` for a refusal that spent no allowance: a KNOWN unspent exit is
/// `false`, but a ledger error makes no claim about a spend — absent (Q01).
fn known_unspent(reason: DenyReason) -> Option<bool> {
    (reason != DenyReason::LedgerUnavailable).then_some(false)
}

/// Where an ask ended — everything its row and its sandbox's streak need.
#[derive(Debug)]
enum Ending {
    /// Timed out or withdrawn before it acted under the permit: nothing spent,
    /// no helper. `backoff_secs` is the sandbox's backoff in force at a
    /// timeout.
    Queued {
        reason: DenyReason,
        backoff_secs: Option<u32>,
    },
    /// A standing record authorized it — a fresh pass under the permit.
    Standing { grant_id: String, counted: bool },
    /// Refused under the permit with no allowance spent: the fresh
    /// classification's reason, a readiness fault, a withdrawal or deadline
    /// before the spend, or the spend's own refusal (`grant_id` names the
    /// record whose spend produced it). `factor` once `ready` was read.
    /// `human_in_loop` follows what decided: `true` where the ask's allowance
    /// did, the named record's own mark on a verifier's refusal, absent when
    /// no record is named.
    Unspent {
        reason: DenyReason,
        grant_id: Option<String>,
        human_in_loop: Option<bool>,
        factor: Option<EnrolledFactor>,
        failure: Option<FactorFailure>,
    },
    /// Refused after the allowance was spent (`counted`: a finite use).
    /// `approved`: a human approved and the recheck refused (R2-Q02).
    Spent {
        reason: DenyReason,
        grant_id: String,
        counted: bool,
        factor: EnrolledFactor,
        failure: Option<FactorFailure>,
        approved: bool,
    },
    /// A human approved, and the spent record still authorizes this sign.
    Approved {
        grant_id: String,
        counted: bool,
        factor: EnrolledFactor,
    },
}

impl Ending {
    fn streak(&self) -> StreakStep {
        match self {
            Self::Queued { .. } | Self::Standing { .. } => StreakStep::Keep,
            Self::Unspent { .. }
            | Self::Spent {
                approved: false, ..
            } => StreakStep::Advance,
            Self::Spent { approved: true, .. } | Self::Approved { .. } => StreakStep::Reset,
        }
    }

    /// The row. Every ask's row carries its wait and its effective timeout.
    /// `human_in_loop` says what DECIDED (decision 3's meaning): `true` where
    /// an allowance did, `false` on a standing allow, and on a verifier's
    /// refusal under the permit the named record's own mark (absent when none
    /// is named). Factor fields exactly once `ready` was read — and never on a
    /// standing allow, where they would read as a human's approval.
    fn into_asked(self, wait_ms: u64, timeout_secs: u32) -> Asked {
        let base = ApprovalFields {
            human_in_loop: Some(true),
            wait_ms: Some(wait_ms),
            timeout_secs: Some(timeout_secs),
            ..ApprovalFields::default()
        };
        match self {
            Self::Queued {
                reason,
                backoff_secs,
            } => Asked {
                verdict: Verdict::Deny(reason),
                spent: false,
                fields: Some(ApprovalFields {
                    counted: Some(false),
                    backoff_secs,
                    ..base
                }),
            },
            Self::Standing { grant_id, counted } => Asked {
                verdict: Verdict::Allow { grant_id },
                spent: counted,
                fields: Some(ApprovalFields {
                    human_in_loop: Some(false),
                    ..base
                }),
            },
            Self::Unspent {
                reason,
                grant_id,
                human_in_loop,
                factor,
                failure,
            } => Asked {
                verdict: Verdict::Deny(reason),
                spent: false,
                fields: Some(ApprovalFields {
                    human_in_loop,
                    counted: known_unspent(reason),
                    grant_id,
                    factor,
                    factor_failure: failure,
                    ..base
                }),
            },
            Self::Spent {
                reason,
                grant_id,
                counted,
                factor,
                failure,
                approved,
            } => Asked {
                verdict: Verdict::Deny(reason),
                spent: false,
                fields: Some(ApprovalFields {
                    counted: Some(counted),
                    grant_id: Some(grant_id),
                    factor: Some(factor),
                    factor_failure: failure,
                    approved: approved.then_some(true),
                    ..base
                }),
            },
            Self::Approved {
                grant_id,
                counted,
                factor,
            } => Asked {
                verdict: Verdict::Allow { grant_id },
                spent: counted,
                fields: Some(ApprovalFields {
                    factor: Some(factor),
                    ..base
                }),
            },
        }
    }
}

/// The two places an ask holds, released together after its streak settles.
struct Held {
    _sheet: OwnedSemaphorePermit,
    _line: OwnedSemaphorePermit,
}

/// One ask, at `on` (P6-20, P6-21).
async fn ask(
    plane: &GrantPlane,
    sign: SelfSeatSign<'_>,
    sandbox: SandboxId,
    inputs: AskInputs,
) -> Asked {
    let enqueued = Instant::now();
    let deadline = enqueued + inputs.approvals.timeout();
    let run = Run {
        plane,
        sign,
        sandbox,
        inputs: &inputs,
        deadline,
    };
    let (ending, held) = run.run().await;
    // The streak first, while this ask still holds the line; then the places.
    inputs.line.settle(ending.streak(), &inputs.approvals);
    drop(held);
    let wait_ms = u64::try_from(enqueued.elapsed().as_millis()).unwrap_or(u64::MAX);
    ending.into_asked(wait_ms, inputs.approvals.timeout_secs)
}

struct Run<'a> {
    plane: &'a GrantPlane,
    sign: SelfSeatSign<'a>,
    sandbox: SandboxId,
    inputs: &'a AskInputs,
    deadline: Instant,
}

impl Run<'_> {
    fn withdrawn(&self) -> bool {
        self.inputs.withdraw.is_cancelled()
    }

    /// The deadline, read on the clock: tokio's timer has millisecond
    /// granularity, so a due `sleep_until` can lose a poll to a ready event.
    fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    fn queued(&self, reason: DenyReason) -> Ending {
        Ending::Queued {
            reason,
            backoff_secs: match reason {
                DenyReason::ApprovalTimeout => self.inputs.line.in_force(),
                _ => None,
            },
        }
    }

    async fn run(&self) -> (Ending, Option<Held>) {
        // Observed from classification: a caller that left while the first
        // pass ran is withdrawn before it takes any place.
        if self.withdrawn() {
            return (self.queued(DenyReason::ApprovalWithdrawn), None);
        }
        let held = tokio::select! {
            biased;
            () = self.inputs.withdraw.cancelled() => {
                return (self.queued(DenyReason::ApprovalWithdrawn), None);
            }
            () = tokio::time::sleep_until(self.deadline) => {
                return (self.queued(DenyReason::ApprovalTimeout), None);
            }
            held = self.queue() => held,
        };
        // Decided AT acquisition: it did nothing under the permit, so it is
        // still a queued exit (Q10: queued exits never feed the backoff).
        if self.withdrawn() {
            return (self.queued(DenyReason::ApprovalWithdrawn), Some(held));
        }
        if self.expired() {
            return (self.queued(DenyReason::ApprovalTimeout), Some(held));
        }
        (self.under_permit().await, Some(held))
    }

    /// The sandbox's line, its backoff, then THE sheet permit.
    async fn queue(&self) -> Held {
        let line = self
            .inputs
            .line
            .line
            .clone()
            .acquire_owned()
            .await
            .expect(NEVER_CLOSED);
        // Only the head reads it, and nobody else of this sandbox can change
        // it while the head holds the line.
        if let Some(until) = self.inputs.line.reopens() {
            tokio::time::sleep_until(until).await;
        }
        let sheet = self
            .inputs
            .approvals
            .sheet
            .clone()
            .acquire_owned()
            .await
            .expect(NEVER_CLOSED);
        Held {
            _sheet: sheet,
            _line: line,
        }
    }

    async fn under_permit(&self) -> Ending {
        // Until the fresh classification decides otherwise, this is an
        // allowance ask. The enrollment reread is read-only and must not
        // hold the sheet permit beyond withdrawal or the enqueue deadline.
        let unspent = |reason, factor: Option<&EnrolledFactor>, failure| Ending::Unspent {
            reason,
            grant_id: None,
            human_in_loop: Some(true),
            factor: factor.cloned(),
            failure,
        };
        let enrolled = tokio::select! {
            biased;
            () = self.inputs.withdraw.cancelled() => {
                return unspent(DenyReason::ApprovalWithdrawn, None, None);
            }
            () = tokio::time::sleep_until(self.deadline) => {
                return unspent(DenyReason::ApprovalTimeout, None, None);
            }
            enrolled = self.inputs.approvals.enrolled(self.inputs.axis) => enrolled,
        };
        // The fresh standing-first classification, BEFORE any helper
        // (R2-Q01, R3-Q01): it spends counted standing records as today and
        // never the allowance. Not cancellable past its ledger await.
        let factors: Vec<EnrolledFactor> = enrolled.iter().map(|(e, _)| e.factor.clone()).collect();
        match self
            .plane
            .self_seat_verify(&self.sign, &factors, now_unix())
            .await
        {
            SelfSeatVerdict::Standing { grant_id, counted } => {
                return Ending::Standing { grant_id, counted };
            }
            SelfSeatVerdict::Deny(denial) => {
                return Ending::Unspent {
                    human_in_loop: denial.human_in_loop,
                    reason: denial.reason,
                    grant_id: denial.grant_id,
                    factor: None,
                    failure: None,
                };
            }
            SelfSeatVerdict::NeedsApproval => {}
        }
        // `NeedsApproval` needs a factor; `enrolled` paired each with its
        // kind's helper. The candidates are fixed HERE, from this one read.
        let no_factor = || Ending::Unspent {
            reason: DenyReason::PromptUnavailable,
            grant_id: None,
            human_in_loop: None,
            factor: None,
            failure: None,
        };
        let candidates = self.inputs.approvals.candidates(&enrolled);
        if candidates.is_empty() {
            return no_factor();
        }
        // The sheet's names, from the daemon's records (P6-24): read HERE,
        // under the permit and before the helper — so a standing sign never
        // pays for the lookup, and a recipe removed while the ask waited
        // already reads as removed. Reads only: a withdrawal or the deadline
        // abandons them, nothing spent. The allowance it names is the spend's
        // (Q04), so the text is finished after the spend.
        let sheet = match &self.inputs.sheet {
            SheetSource::Records(sources) => tokio::select! {
                biased;
                () = self.inputs.withdraw.cancelled() => {
                    return unspent(DenyReason::ApprovalWithdrawn, None, None);
                }
                () = tokio::time::sleep_until(self.deadline) => {
                    return unspent(DenyReason::ApprovalTimeout, None, None);
                }
                facts = sources.facts(self.sandbox, &self.sign) => {
                    Sheet::Draft(SheetDraft::from_facts(&facts))
                }
            },
            #[cfg(test)]
            SheetSource::Fixed(text) => Sheet::Fixed(text.clone()),
            #[cfg(test)]
            SheetSource::Held {
                text,
                entered,
                release,
            } => {
                entered.notify_one();
                tokio::select! {
                    biased;
                    () = self.inputs.withdraw.cancelled() => {
                        return unspent(DenyReason::ApprovalWithdrawn, None, None);
                    }
                    () = tokio::time::sleep_until(self.deadline) => {
                        return unspent(DenyReason::ApprovalTimeout, None, None);
                    }
                    () = release.notified() => Sheet::Fixed(text.clone()),
                }
            }
        };
        // Readiness (review F1): a fault here spends nothing. The candidates in
        // order (P7-17), all under THIS permit and THIS deadline: the next is
        // tried only after a `Failed` — never after the deadline, never after
        // `ready` — and only the last-tried factor's failure reaches the row;
        // an earlier one is a WARN (Q8). Withdrawal is read before each try.
        let mut tries = candidates.into_iter().peekable();
        let (pending, enrollment) = loop {
            // Never empty here (checked above); the arm keeps it total.
            let Some((enrollment, helper)) = tries.next() else {
                return no_factor();
            };
            let readiness = tokio::select! {
                biased;
                () = self.inputs.withdraw.cancelled() => {
                    return unspent(DenyReason::ApprovalWithdrawn, None, None);
                }
                readiness = runner::start_sign(helper, &enrollment.path, self.deadline) => readiness,
            };
            match readiness {
                Readiness::Ready(pending) => break (pending, enrollment),
                Readiness::Failed(failure) if tries.peek().is_none() => {
                    return unspent(DenyReason::ApprovalFailed, None, Some(failure));
                }
                Readiness::Failed(failure) => tracing::warn!(
                    target: "approval",
                    factor_kind = enrollment.factor.kind.as_str(),
                    // Two keys of one kind (G6) are told apart only by this.
                    factor_fingerprint = %enrollment.factor.public_key.fingerprint(),
                    factor_failure = failure.as_str(),
                    // "If the deadline allows": past it, the next try returns
                    // `DeadlinePassed` without spawning (the code security
                    // review's S23, F1-2).
                    "an approval factor failed before ready; asking with the next enrolled factor \
                     if the deadline allows"
                ),
                Readiness::DeadlinePassed => {
                    return unspent(DenyReason::ApprovalTimeout, None, None);
                }
            }
        };
        #[cfg(test)]
        let pending = pending.with_child_drop_observer(
            self.inputs
                .hooks
                .helper_drop
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
        let factor = &enrollment.factor;
        // After `ready`: still nothing spent (G5, O1).
        if self.withdrawn() {
            return unspent(DenyReason::ApprovalWithdrawn, Some(factor), None);
        }
        if self.expired() {
            return unspent(DenyReason::ApprovalTimeout, Some(factor), None);
        }
        // The fresh spend-last call (Q04). NEVER inside a `select!`: it
        // commits inside `try_spend`, and a dropped spend would consume a use
        // no row records. A withdrawal or the deadline during it is RETAINED
        // and read after it, and the spend's own result comes first (R2-Q03).
        let (grant_id, counted, any_user) = match self
            .plane
            .self_seat_spend(&self.sign, &factors, now_unix())
            .await
        {
            ApprovalSpend::Standing { grant_id, counted } => {
                // The ready helper is dismissed here (dropped with `pending`).
                return Ending::Standing { grant_id, counted };
            }
            ApprovalSpend::Deny(denial) => {
                return Ending::Unspent {
                    human_in_loop: denial.human_in_loop,
                    reason: denial.reason,
                    grant_id: denial.grant_id,
                    factor: Some(factor.clone()),
                    failure: None,
                };
            }
            ApprovalSpend::Pending {
                grant_id,
                counted,
                any_user,
            } => (grant_id, counted, any_user),
        };
        let spent = |reason, failure, approved| Ending::Spent {
            reason,
            grant_id: grant_id.clone(),
            counted,
            factor: factor.clone(),
            failure,
            approved,
        };
        // A successful spend stays spent: no sheet follows (review F6, O1).
        if self.withdrawn() {
            return spent(DenyReason::ApprovalWithdrawn, None, false);
        }
        if self.expired() {
            return spent(DenyReason::ApprovalTimeout, None, false);
        }
        let mut nonce = [0u8; APPROVAL_NONCE_LEN];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
        let sandbox_id = self.sandbox.0.to_string();
        let request = ApprovalRequest::ssh_sign(
            &nonce,
            &SshSignApproval {
                key_blob: &self.inputs.request.key_blob,
                data: &self.inputs.request.data,
                flags: self.inputs.request.flags,
                grant_id: &grant_id,
                sandbox_id: &sandbox_id,
            },
        );
        // The sheet's text, for THIS allowance: synchronous, nothing awaits.
        let sheet = sheet.text(&grant_id, any_user, counted);
        // Withdrawal, then the deadline, then the answer — one biased order
        // (Q03; the runner orders the last two). Dropping the pending ask
        // kills the helper, which dismisses its sheet.
        #[cfg(test)]
        fire(&self.inputs.hooks.sheet);
        let answer = tokio::select! {
            biased;
            () = self.inputs.withdraw.cancelled() => None,
            answer = pending.ask(&request, &sheet, self.deadline) => Some(answer),
        };
        // The answer line is the point of no return: from here nothing awaits,
        // and a later withdrawal affects delivery only.
        #[cfg(test)]
        fire(&self.inputs.hooks.answer);
        match answer {
            None => spent(DenyReason::ApprovalWithdrawn, None, false),
            Some(Answer::DeadlinePassed) => spent(DenyReason::ApprovalTimeout, None, false),
            Some(Answer::Declined) => spent(DenyReason::ApprovalDeclined, None, false),
            Some(Answer::Failed(failure)) => {
                spent(DenyReason::ApprovalFailed, Some(failure), false)
            }
            Some(Answer::Signed(signature)) => {
                if !factor.public_key.verify(&request, &signature) {
                    return spent(
                        DenyReason::ApprovalFailed,
                        Some(FactorFailure::SignatureInvalid),
                        false,
                    );
                }
                // A human approved. Does the SPENT record still authorize this
                // sign, in the live context? Synchronous (R2-Q02).
                match self
                    .plane
                    .self_seat_recheck(&self.sign, &grant_id, now_unix())
                {
                    Ok(()) => Ending::Approved {
                        grant_id: grant_id.clone(),
                        counted,
                        factor: factor.clone(),
                    },
                    Err(reason) => spent(reason, None, true),
                }
            }
        }
    }
}

/// What the client did while a verdict was pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Client {
    /// Still there.
    Open,
    /// It closed its end (EOF): the ask was withdrawn.
    Gone,
    /// Its socket failed: the ask was withdrawn.
    Failed,
}

/// The door's half of the withdrawal watch (P6-21, Q3), in `drive`: await
/// `verdict` while reading the client, so a caller that goes away mid-ask
/// withdraws it (`withdraw` cancelled) instead of holding a sheet for a
/// signature nobody will receive.
///
/// Reads in the `select!` itself, not in a second task: the socket is the
/// door's `&mut` borrow. `read` is cancel-safe, so a byte is either kept or
/// never taken; what the client pipelines behind the pending sign is returned
/// IN ORDER for the door to hand the driver afterwards — never lost. The
/// buffer stops at [`SIDE_BUFFER_CAP`]; past it this stops reading (the
/// client's writes wait in its socket, as they do today during every verdict)
/// and a later EOF goes unobserved until the verdict ends on its own bound.
pub(crate) async fn watch_client<S, F>(
    socket: &mut S,
    withdraw: &CancellationToken,
    verdict: F,
) -> (F::Output, Zeroizing<Vec<u8>>, Client)
where
    S: AsyncRead + Unpin,
    F: std::future::Future,
{
    let mut verdict = std::pin::pin!(verdict);
    let mut pipelined = Zeroizing::new(Vec::new());
    let mut chunk = Zeroizing::new([0u8; 4096]);
    let mut client = Client::Open;
    loop {
        let room = SIDE_BUFFER_CAP
            .saturating_sub(pipelined.len())
            .min(chunk.len());
        tokio::select! {
            biased;
            out = &mut verdict => return (out, pipelined, client),
            read = socket.read(&mut chunk[..room]), if client == Client::Open && room > 0 => {
                match read {
                    Ok(0) => {
                        client = Client::Gone;
                        withdraw.cancel();
                    }
                    Ok(n) => pipelined.extend_from_slice(&chunk[..n]),
                    Err(_) => {
                        client = Client::Failed;
                        withdraw.cancel();
                    }
                }
            }
        }
    }
}

// The ask's tables against the rig's fake helpers. Compiled three times: here
// with ONE enrolled factor (Touch ID's); in `two_factor` with a YubiKey factor
// enrolled beside it under the production selection, `SELECTION`, Touch ID
// answering; in `token_first` with the same two, `Live` and `prefer_factor =
// "yubikey_piv"`, the YubiKey answering (gortyn/7.3, P7-19).
// Tables that fix their own enrolled set sit under `one_factor_only!` and run
// once.
#[cfg(test)]
macro_rules! one_factor_only {
    ($($item:item)*) => { $($item)* };
}
#[cfg(test)]
const RIG_FACTORS: usize = 1;
#[cfg(test)]
const RIG_PREFER: Option<FactorKind> = None;
#[cfg(test)]
const RIG_SELECTION: Selection = Selection::Live;
#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ask_selection_proptest.rs"]
mod selection_proptest;

// P7-19: the same tables with two enrolled factors, each kind answering.
#[cfg(test)]
#[path = "ask_token_first_tests.rs"]
mod token_first;
#[cfg(test)]
#[path = "ask_two_factor_tests.rs"]
mod two_factor;
