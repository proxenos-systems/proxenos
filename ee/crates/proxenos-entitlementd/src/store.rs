// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The rail-agnostic subscription store (byzantion/10.3): SQLite over this
//! workspace's OWN migration set (append-only from birth; see
//! `migrations/0001_subscriptions.sql` for the schema commentary, including
//! the H5(a) birth constraints).
//!
//! [`SubscriptionRepo`] is the seam the service core consumes — deliberately
//! rail-agnostic (a mint decision never sees which rail paid). The 10.4 rail
//! fold (bind/renew/expire writes) appends methods here; the `comp` CLI's
//! writes are inherent methods on [`SqliteSubscriptionRepo`] because they are
//! operator tooling for ONE rail, not part of the rail-agnostic seam.

use std::path::Path;
use std::sync::Arc;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{ConnectOptions as _, Connection as _, Row as _, SqliteConnection, SqlitePool};
use tokio::sync::Mutex;

use crate::appstore::fold::{NotificationEvent, RowMutation, decide};
use crate::appstore::model::Environment;
use crate::appstore::order::{self, Held, Place, Says, Word};

/// Every column [`row_to_subscription`] reads, in one place — four queries
/// select the same set, and a list that drifts between them fails at runtime
/// rather than at compile time.
const SUBSCRIPTION_COLUMNS: &str = "id, root_pub_hash, rail, rail_subscription_id, status, \
     current_period_end, rebind_count, rebound_at, plan, environment, \
     last_event_signed_date, superseded_rail_subscription_id, created_at, updated_at";

/// The two billing rails, from birth (ADR 0028). Store discriminants are the
/// append-only strings `app_store` | `comp` (CHECK-constrained in the schema).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    /// The Apple IAP rail (wired at 10.4).
    AppStore,
    /// Operator-granted, time-boxed $0 subscriptions (the on-box CLI).
    Comp,
}

impl Rail {
    /// The append-only store discriminant.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppStore => "app_store",
            Self::Comp => "comp",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "app_store" => Some(Self::AppStore),
            "comp" => Some(Self::Comp),
            _ => None,
        }
    }
}

/// Row status. An `Inactive` app_store row is kept while the H5 rebind
/// bookkeeping can still need it, and deleted by the retention sweep 180 days
/// after its period ended ([`retention`]); comp removal hard-deletes (the
/// operator is the record there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionStatus {
    /// The row grants entitlement while `current_period_end` covers `now`.
    Active,
    /// Deactivated (lapsed, refunded, or rebound-away at 10.4).
    Inactive,
}

impl SubscriptionStatus {
    /// The append-only store discriminant.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(Self::Active),
            "inactive" => Some(Self::Inactive),
            _ => None,
        }
    }
}

/// One subscription grant for one mesh root. Timestamps are unix seconds
/// (INTEGER columns; the divergence from the root store's RFC-3339 TEXT
/// convention is deliberate — see the migration header).
#[derive(Debug, Clone)]
pub struct Subscription {
    /// Row id.
    pub id: i64,
    /// 64 lowercase hex chars — SHA-256 over the root's 65-byte SEC1 key.
    pub root_pub_hash: String,
    /// Which rail granted this row.
    pub rail: Rail,
    /// The rail's own id (app_store: originalTransactionId); `None` for comp.
    pub rail_subscription_id: Option<String>,
    /// Active/inactive (see [`Subscription::active_at`] for the full gate).
    pub status: SubscriptionStatus,
    /// Exclusive upper bound, unix seconds; `None` = never expires.
    pub current_period_end: Option<i64>,
    /// H5(a) bookkeeping — how many times the rail id was rebound (10.4 logic).
    pub rebind_count: i64,
    /// H5(a) bookkeeping — when the last rebind happened.
    pub rebound_at: Option<i64>,
    /// The rail's product identity (Apple `productId`); `None` for comp.
    pub plan: Option<String>,
    /// Apple's environment for this row; `None` for comp (migration 0002).
    pub environment: Option<String>,
    /// `signedDate` of the newest Apple artifact about the purchase this row
    /// holds, in Apple's MILLISECONDS. It orders only the words on that same
    /// purchase, and a later purchase replaces it, even with an earlier time
    /// ([`crate::appstore::order`]).
    pub last_event_signed_date: Option<i64>,
    /// The transaction id this row used to hold before being rebound away.
    pub superseded_rail_subscription_id: Option<String>,
    /// Row creation, unix seconds.
    pub created_at: i64,
    /// Last write, unix seconds.
    pub updated_at: i64,
}

/// The product ids that buy a PREMIUM relay voucher (release-readiness T8.1,
/// RT2-03): the production and beta yearly subscriptions. Each ring's
/// deployment admits only its own id (`PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS`),
/// so listing both here widens neither ring. The monthly id was never
/// registered and maps to nothing.
const PAID_RELAY_PLANS: [&str; 2] = [
    "systems.proxenos.relay.yearly",
    "systems.proxenos.beta.relay.yearly",
];

/// The redemption table: the voucher tier a row of `(rail, plan)` buys, or
/// `None` when it buys none (RT2-03).
///
/// Pure and compiled in, deliberately: admitting a product id at the App Store
/// rail is configuration, and before this table any configured id (a tip jar,
/// a retired plan) redeemed as a paid relay. Configuration may now admit a
/// purchase; only a release can make it buy a tier. A comp row is the
/// operator's own grant and carries no plan; a comp row WITH a plan is not a
/// shape anything writes, so it buys nothing.
pub fn redemption_tier(rail: Rail, plan: Option<&str>) -> Option<u32> {
    match (rail, plan) {
        (Rail::Comp, None) => Some(proxenos_mesh_cert::VOUCHER_TIER_PREMIUM),
        (Rail::AppStore, Some(plan)) if PAID_RELAY_PLANS.contains(&plan) => {
            Some(proxenos_mesh_cert::VOUCHER_TIER_PREMIUM)
        }
        _ => None,
    }
}

/// What a redemption accepts BEYOND status and period.
///
/// Deliberately a struct rather than a bare environment argument: the
/// [`SubscriptionRepo`] seam stays rail-agnostic in SHAPE — a future rail adds
/// a field here rather than a second parameter — and the mint still never
/// learns which rail paid (the signer surface takes no rail input).
#[derive(Debug, Clone, Copy, Default)]
pub struct RedemptionPolicy {
    /// The Apple environment this deployment admits, or `None` when the App
    /// Store rail is not configured. Applied to `app_store` rows ONLY.
    pub app_store_environment: Option<Environment>,
}

impl RedemptionPolicy {
    /// Whether this deployment may redeem `row` at all — deployment scope, not
    /// time.
    ///
    /// Comp rows are exempt by construction: they carry no environment
    /// (migration 0002 leaves the column NULL for them) and are the operator's
    /// own record, not Apple's.
    fn admits(&self, row: &Subscription) -> bool {
        match row.rail {
            Rail::Comp => true,
            // H6's "ENFORCE ... not merely record it", carried from admission to
            // redemption: strict equality on the PARSED value, never a string
            // compare, so a future Apple environment fails closed rather than
            // matching by accident. All three degenerate cases — no configured
            // rail, a row with no recorded environment, a row recording a value
            // this binary cannot parse — refuse.
            Rail::AppStore => match (self.app_store_environment, row.environment.as_deref()) {
                (Some(admitted), Some(recorded)) => Environment::parse(recorded) == Some(admitted),
                _ => false,
            },
        }
    }
}

impl Subscription {
    /// What the ordering rule reads of this row ([`crate::appstore::order`]).
    pub(crate) fn held(&self) -> Held {
        Held {
            end: self.current_period_end,
            signed_ms: self.last_event_signed_date,
            active: self.status == SubscriptionStatus::Active,
            rebinds: self.rebind_count,
        }
    }

    /// The TEMPORAL half of the gate: active status AND (`current_period_end`
    /// absent OR strictly in the future — the exclusive bound, matching the
    /// voucher payload's grain).
    ///
    /// NOT the whole redemption predicate — see [`Subscription::redeemable_at`].
    /// A row can be perfectly live and still not redeemable HERE: a sandbox row
    /// in a production deployment is exactly that.
    pub fn active_at(&self, now_unix: i64) -> bool {
        self.status == SubscriptionStatus::Active
            && self.current_period_end.is_none_or(|end| now_unix < end)
    }

    /// The ONE definition of "this row entitles at `now`, in THIS deployment" —
    /// what `/v1/voucher` asks. [`Subscription::active_at`] AND the deployment
    /// scope.
    pub fn redeemable_at(&self, now_unix: i64, policy: RedemptionPolicy) -> bool {
        self.active_at(now_unix) && policy.admits(self)
    }
}

/// What the store knows about a root at `now`, for ONE requested tier — the
/// `/v1/voucher` decision input. The two refusal arms are deliberately
/// distinct (PRD 10.3): the caller holds the full root key (the hash
/// preimage — the 0046 §11 Q3 auth bar), so lapsed-vs-never is not an oracle
/// worth collapsing. Both are judged over the rows that redeem for the
/// requested tier ([`redemption_tier`]); a row of another plan is invisible.
#[derive(Debug)]
pub enum RootStatus {
    /// No row of the requested tier exists for this root (the 404 arm).
    /// `unredeemable`: an ACTIVE row's plan buys no tier at all (RT2-03's
    /// table), so the route can warn the operator; the answer is the same.
    Unknown { unredeemable: bool },
    /// Rows of the tier exist but none entitles at `now` (the 403 arm).
    /// `unredeemable` as for [`Self::Unknown`].
    Inactive { unredeemable: bool },
    /// A row of the tier entitles at `now`; carries the one selected.
    ///
    /// Boxed: `Subscription` grew past clippy's large-variant threshold with
    /// migration 0002's columns, and the two refusal arms carry no data. One
    /// allocation per voucher request, on a path that then does an ECDSA sign.
    Active(Box<Subscription>),
}

/// How many times one Apple transaction may be rebound to a different mesh
/// root within a billing period before the service refuses (H5(a)'s "≈3").
///
/// Rebinding is legitimate — a re-rooted fleet after the ADR-0014 phone
/// migration, a replaced device — so it cannot be forbidden. But it is also
/// precisely how a single $0 introductory trial would be farmed across N
/// meshes, so it is bounded. The counter resets on a period advance, which is
/// what makes the bound "per period" without a separate window column.
pub const MAX_REBINDS_PER_PERIOD: i64 = 3;

/// What [`SqliteSubscriptionRepo::bind_app_store_transaction`] did. Returned
/// rather than inferred so the caller can log the rebind case distinctly —
/// it is the one worth noticing in operations.
///
/// Every variant carries the period the ROW holds when the call returns, which
/// is not always the one the submitted artifact carried: `Unchanged` keeps the
/// prior period by definition. The caller has no other way to learn that — it
/// holds only what it submitted — so echoing the submission would name an expiry
/// the store does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindOutcome {
    /// First bind of this transaction.
    Created {
        /// The new row.
        id: i64,
        /// The period the row now holds.
        current_period_end: Option<i64>,
    },
    /// Same mesh, and the artifact counts: it names a later purchase, or it is
    /// a newer word on the one the row holds. The latter refreshes
    /// plan/environment and the signing time, and leaves the period and the
    /// rebind counter alone (byzantion/10.4a).
    Updated {
        /// The row updated.
        id: i64,
        /// The period the row now holds — the PRIOR one unless this artifact
        /// advanced it.
        current_period_end: Option<i64>,
    },
    /// Same mesh, and nothing was written: the artifact is no newer than the
    /// row's word on that purchase (a replay or an out-of-order delivery), or it
    /// names an earlier purchase than the row holds. Deliberately a success:
    /// neither is the caller's fault, and neither may move the row.
    Unchanged {
        /// The untouched row.
        id: i64,
        /// The period the untouched row holds.
        current_period_end: Option<i64>,
    },
    /// The transaction moved to a DIFFERENT mesh root.
    Rebound {
        /// The new active row.
        id: i64,
        /// The new cumulative count for this period.
        rebind_count: i64,
        /// The period the new row holds. Never less than the one it replaces: a
        /// copy of an earlier purchase does not move a row.
        current_period_end: Option<i64>,
    },
}

/// The result of [`SqliteSubscriptionRepo::apply_notification`]: what the fold
/// decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedFold {
    /// The decision — see [`crate::appstore::fold::RowMutation`].
    pub mutation: RowMutation,
}

/// Why a bind was refused. Distinct from [`StoreError`] because the rate arm
/// is a POLICY refusal the caller surfaces to the client, not a fault.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    /// This transaction has already been rebound the maximum number of times
    /// in the current period ([`MAX_REBINDS_PER_PERIOD`]).
    #[error("transaction rebound too many times this period ({rebind_count})")]
    RebindRateExceeded {
        /// The count already recorded (the attempt would have exceeded it).
        rebind_count: i64,
    },
    /// The presented artifact does not count against the row
    /// ([`crate::appstore::order::next`]) AND it names a DIFFERENT mesh root: it
    /// is not newer than the row's word on the same purchase, or it names an
    /// EARLIER purchase, however lately Apple signed it.
    ///
    /// Such an artifact may RECONFIRM a binding — that is the same-root
    /// `Unchanged` arm, deliberately a success — but it may never MOVE one. An
    /// archived pre-refund JWS carries no `revocationDate`, so nothing upstream
    /// of the store refuses it; this is where it stops. A phone that has not
    /// fetched the latest renewal yet is refused here too, until it has.
    #[error(
        "artifact is not newer than the binding it would move, or names an earlier purchase \
         (presented {signed_date_ms}, row {row_signed_date_ms})"
    )]
    RebindStaleArtifact {
        /// The presented artifact's stamp.
        signed_date_ms: i64,
        /// The stamp the row has already folded; `i64::MIN` for a row that has
        /// none.
        row_signed_date_ms: i64,
    },
    /// The row holding this transaction is INACTIVE — lapsed, refunded, or
    /// already rebound away — and the presented artifact carries no later
    /// period, so there is no live subscription to move.
    ///
    /// Deliberately not a blanket "never rebind out of inactive": a genuine
    /// resubscribe keeps the same `originalTransactionId` and DOES carry a
    /// later period, and a re-rooted mesh must still be able to claim it.
    /// Carrying a later period is the line between the two.
    #[error("cannot rebind an inactive subscription without a later period (row {row_id})")]
    RebindSubscriptionInactive {
        /// The inactive row the rebind would have moved out of.
        row_id: i64,
    },
    /// This transaction has never been bound, and the caller has not confirmed
    /// with the rail that it is still live.
    ///
    /// **Not a client-facing refusal.** It is the store telling its caller
    /// "this is a first bind — go ask the rail and call again", which is why
    /// [`FirstBindLiveness`] exists as a parameter rather than the caller
    /// deciding for itself whether a row is there. The existence predicate
    /// lives here, in the transaction that acts on it; a second copy in the
    /// handler would drift from it.
    #[error("a first bind needs the rail's confirmation that the subscription is live")]
    FirstBindNeedsRailConfirmation,
    /// An underlying store fault.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Whether the RAIL has confirmed, at this moment, that the subscription is
/// live — the precondition for CREATING a binding.
///
/// The arms that find a row do not consult it and do not need it: they have the
/// row's own event history, which is what the phase-10 audit's P3 guards
/// compare against. A first bind has no such history, so every one of those
/// guards is structurally inapplicable, and the artifact itself cannot help —
/// a purchase refunded after signing carries no `revocationDate`, and the
/// `REFUND` notification that would have said so was dropped by the fold's
/// Rule 1 with a 200 that Apple never retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstBindLiveness {
    /// The rail was asked and answered "live".
    Confirmed,
    /// The rail was not asked. A create is refused; every other arm is
    /// unaffected.
    NotConsulted,
}

/// How long a row is kept after its paid period ended: 180 days
/// (owed/release-readiness/t13/67; the number the privacy policy publishes).
pub const RETENTION_AFTER_PERIOD_END_SECS: i64 = 180 * 86_400;

/// What the retention sweep does with one row at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    /// Not yet due, or a row with no period end (an open-ended comp grant):
    /// that one leaves only by `comp remove` or `root delete`.
    Keep,
    /// The period ended at least [`RETENTION_AFTER_PERIOD_END_SECS`] ago.
    Delete,
    /// Due by the clock, but an `app_store` row Apple never told us had ended:
    /// still marked active, and the newest Apple-signed artifact folded into
    /// it is dated BEFORE its period end.
    ///
    /// This arm is what keeps a wrong HOST clock from deleting a paying
    /// subscriber: a clock half a year ahead makes every dated row look due,
    /// and a delete under `secure_delete` does not come back. Apple does not
    /// sign in the future, so while a period has not really ended every
    /// artifact about it is dated before its end, and the row lands here
    /// whatever the host clock reads. The price is a row whose `EXPIRED`
    /// never reached us; the sweep counts it and the operator removes it with
    /// `root delete`.
    HeldStillActive,
}

/// The ONE retention rule, for both rails: a row is due once `now` reaches its
/// period end plus [`RETENTION_AFTER_PERIOD_END_SECS`].
///
/// Deliberately the period end alone, never `updated_at`: later Apple events
/// about an ended subscription move that stamp, and the published number has
/// to be a ceiling. The addition is checked; a period end too large to add to
/// is never due.
///
/// `last_event_signed_date` (Apple's milliseconds) decides only the hold. The
/// `active` mark alone would not do: `/v1/subscribe` re-marks an ENDED row
/// active when its own mesh presents a strictly newer copy of the same
/// purchase, and such a row would then be held for ever. That copy is signed
/// after the `EXPIRED` it had to be newer than, so after the period end, and
/// it is the evidence, by Apple's clock, that the period ended unrenewed. A
/// row with no stamp is held: nothing Apple signed says it ended.
pub fn retention(
    rail: Rail,
    status: SubscriptionStatus,
    current_period_end: Option<i64>,
    last_event_signed_date: Option<i64>,
    now_unix: i64,
) -> Retention {
    let Some(period_end) = current_period_end else {
        return Retention::Keep;
    };
    let due = period_end
        .checked_add(RETENTION_AFTER_PERIOD_END_SECS)
        .is_some_and(|deadline| now_unix >= deadline);
    if !due {
        return Retention::Keep;
    }
    // Whole seconds, floored: `ms / 1000 < end` is `ms < end * 1000` without
    // the multiplication that could overflow.
    let signed_in_period = last_event_signed_date.is_none_or(|ms| ms.div_euclid(1000) < period_end);
    match (rail, status) {
        (Rail::AppStore, SubscriptionStatus::Active) if signed_in_period => {
            Retention::HeldStillActive
        }
        _ => Retention::Delete,
    }
}

/// What one retention sweep did. Counts only — no root hash and no transaction
/// id leaves the store through this (the future/0189 rule for the log line).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SweepOutcome {
    /// `app_store` rows deleted.
    pub deleted_app_store: u64,
    /// `comp` rows deleted.
    pub deleted_comp: u64,
    /// Rows left in place as [`Retention::HeldStillActive`].
    pub held_still_active: u64,
    /// Whether the write-ahead log was emptied afterwards. `false` means a
    /// reader held it past the busy timeout, or the checkpoint failed (that
    /// error is logged at WARN on its own line); the next sweep tries again.
    pub wal_truncated: bool,
}

/// How often `serve` sweeps: once a day, after the sweep at start.
pub const RETENTION_SWEEP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(86_400);

/// Sweep now, then every `every`, for the life of the process (`serve` spawns
/// this once). The clock is the host's, the one the voucher mint reads.
///
/// One line per sweep, counts only. It is a WARN when rows were held or the
/// log was not emptied, because both are an operator's to look at; a failed
/// sweep is a WARN too, and the next tick tries again.
pub async fn run_retention_sweeps(repo: SqliteSubscriptionRepo, every: std::time::Duration) {
    let mut tick = tokio::time::interval(every);
    loop {
        tick.tick().await;
        let Ok(now) = i64::try_from(crate::routes::now_unix()) else {
            continue;
        };
        match repo.sweep_ended_rows(now).await {
            Ok(outcome) if outcome.held_still_active > 0 || !outcome.wal_truncated => {
                tracing::warn!(
                    event = "retention_sweep",
                    deleted_app_store = outcome.deleted_app_store,
                    deleted_comp = outcome.deleted_comp,
                    held_still_active = outcome.held_still_active,
                    wal_truncated = outcome.wal_truncated,
                    "retention sweep needs a look: rows past 180 days that nothing ever \
                     ended were kept, or the write-ahead log was not emptied \
                     (README: Retention and deletion)"
                );
            }
            Ok(outcome) => tracing::info!(
                event = "retention_sweep",
                deleted_app_store = outcome.deleted_app_store,
                deleted_comp = outcome.deleted_comp,
                held_still_active = outcome.held_still_active,
                wal_truncated = outcome.wal_truncated,
                "retention sweep done"
            ),
            Err(error) => tracing::warn!(
                event = "retention_sweep_failed",
                %error,
                "retention sweep failed; the next one retries"
            ),
        }
    }
}

/// What [`SqliteSubscriptionRepo::delete_comp_rows`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompDelete {
    /// How many comp rows were removed.
    pub rows: u64,
    /// Whether the write-ahead log was emptied afterwards (see
    /// [`SweepOutcome::wal_truncated`]).
    pub wal_truncated: bool,
}

/// Which rows that may still entitle a mesh
/// [`SqliteSubscriptionRepo::delete_root_rows`] may delete. Two permissions,
/// because they end two different things: such a row under another root is
/// another mesh's purchase, which a request for this root does not prove
/// (rr-entitlement-delete-1). Neither covers the other's rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveRows {
    /// The requested root's own rows that entitle right now, its free relay
    /// registration among them.
    pub this_root: bool,
    /// Rows under other roots that hold the same Apple purchase and are still
    /// marked active, whatever their period end. A renewal Apple has not told
    /// us of yet looks just like an ended row, and once the row is gone its
    /// notice finds nothing to renew (rr-entitlement-delete-2).
    pub other_roots: bool,
}

/// What [`SqliteSubscriptionRepo::delete_root_rows`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootDelete {
    /// Every row the request reaches is gone.
    Deleted {
        /// How many rows were removed, under any root.
        rows: u64,
        /// How many of them entitled at the time.
        live: u64,
        /// How many of them were under other roots.
        other_roots: u64,
        /// Whether the root's free relay registration was removed as well. It
        /// is in none of the counts.
        basic_registration: bool,
        /// Whether the write-ahead log was emptied afterwards (see
        /// [`SweepOutcome::wal_truncated`]).
        wal_truncated: bool,
    },
    /// Nothing was deleted: the [`LiveRows`] the caller gave do not cover every
    /// row that needs one. The counts are of the rows not covered.
    Refused {
        /// Rows of the requested root that entitle right now.
        this_root: u64,
        /// Rows under other roots that are still marked active.
        other_roots: u64,
        /// Whether the requested root's free relay registration is live and the
        /// caller's [`LiveRows`] does not cover it.
        basic_registration: bool,
    },
}

/// Store faults. `UnknownDiscriminant` means a row written by a NEWER schema
/// vocabulary reached this binary — refuse the row loudly, never coerce.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Query/connection failure.
    #[error("subscription store: {0}")]
    Db(#[from] sqlx::Error),
    /// Migration failure at open.
    #[error("subscription store migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// A row carries a discriminant this binary does not know.
    #[error("subscription row {id} carries an unknown {column} discriminant")]
    UnknownDiscriminant {
        /// The offending row.
        id: i64,
        /// Which column refused.
        column: &'static str,
    },
    /// Writing the free relay registrations again did not store every row, so
    /// nothing was changed.
    #[error("writing the free relay registrations again would have lost rows")]
    RegistrationsLost,
}

/// Open (creating if missing) + migrate the store at `path`. The only door to
/// a pool — every caller (serve, the comp CLI, tests) gets the same WAL +
/// migration treatment.
///
/// `busy_timeout` is deliberately left at sqlx's 5 s default: the
/// read-decide-write paths begin IMMEDIATE, so contention parks at BEGIN where
/// the busy handler CAN help, and a request holds the write lock for a few small
/// statements against a local file. The hourly rewrite of the free relay
/// registrations holds it longer, for well under a second when they are at their
/// cap. Readers never contend at all — WAL readers do not block writers, and
/// `/v1/voucher` reads outside any transaction.
pub async fn open(path: &Path) -> Result<SqlitePool, StoreError> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        // owed/release-readiness/t13/67: a deleted row's bytes are zeroed in
        // the database file, not left in a free cell. Per connection, so it is
        // set here, on the one door every pooled connection comes through.
        // The write-ahead log is the other copy: see `truncate_wal`.
        .pragma("secure_delete", "ON")
        // sqlx logs each statement at `debug`, and at `warn`, which a
        // deployment shows, one that takes a second. Such a line on a free
        // relay registration is a time beside a sign-up ([`crate::basic`]). The
        // switch is made here for both sides, so the paid routes lose these
        // lines too.
        .disable_statement_logging();
    let pool = SqlitePoolOptions::new()
        // A connection still inside a transaction must not go back into the
        // pool: it holds the write lock, so every other connection's writes
        // fail until it closes. Before sqlx 0.9 a request dropped inside its
        // `begin_with` could leave one there.
        .after_release(|conn, _| {
            Box::pin(async move {
                // This reads sqlx's own count, so it does not see a BEGIN run
                // as a plain query.
                if !conn.is_in_transaction() {
                    return Ok(true);
                }
                // An ordinary dropped `Transaction` can still read as open: its
                // rollback is only queued. The ping waits for it.
                conn.ping().await?;
                if !conn.is_in_transaction() {
                    return Ok(true);
                }
                tracing::warn!(
                    "a database connection came back to the pool counted as inside a \
                     transaction; closing it, which rolls back any transaction still open"
                );
                Ok(false)
            })
        })
        .connect_with(opts)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// The rail-agnostic seam the service core consumes. Object-safe (the router
/// state could hold it as a trait object beside [`crate::signer::VoucherSigner`];
/// today the state holds the concrete SQLite impl and calls through the trait).
#[async_trait::async_trait]
pub trait SubscriptionRepo: Send + Sync {
    /// Classify a root at `now` under this deployment's `policy` — see
    /// [`RootStatus`] and [`RedemptionPolicy`].
    ///
    /// `policy` is the one dent in this seam's rail-agnosticism, and it is
    /// deliberate: the alternative is the route re-implementing half the
    /// predicate, which is exactly the fragmentation `active_at` was written to
    /// prevent. The mint still learns nothing about which rail paid.
    async fn root_status(
        &self,
        root_pub_hash: &str,
        tier: u32,
        now_unix: i64,
        policy: RedemptionPolicy,
    ) -> Result<RootStatus, StoreError>;
}

/// The SQLite implementation (the only one; a second arrives with 10.4's
/// hermetic rail tests if a fake proves worth it).
#[derive(Clone)]
pub struct SqliteSubscriptionRepo {
    pool: SqlitePool,
    /// Held while the write-ahead log is emptied, see `truncate_wal`.
    checkpoint: Arc<Mutex<()>>,
}

impl SqliteSubscriptionRepo {
    /// Wrap an [`open`]ed pool.
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            checkpoint: Arc::default(),
        }
    }

    /// The same store over connections of its own, at most `count` of them, and
    /// a wait of at most `wait` for a free one. Everything else about them is as
    /// [`open`] set it, and the two stores empty the write-ahead log in turn.
    ///
    /// The database still has one writer at a time, whichever store it is.
    pub(crate) fn on_its_own_connections(&self, count: u32, wait: std::time::Duration) -> Self {
        let options = self.pool.options().clone();
        Self {
            pool: options
                .max_connections(count)
                .acquire_timeout(wait)
                .connect_lazy_with(self.pool.connect_options().as_ref().clone()),
            checkpoint: self.checkpoint.clone(),
        }
    }

    /// The underlying pool — for tests seeding rows the 10.3 surface has no
    /// writer for (app_store rows arrive with the 10.4 rail).
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Every row for a root, oldest first.
    pub async fn rows_for_root(
        &self,
        root_pub_hash: &str,
    ) -> Result<Vec<Subscription>, StoreError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions \
             WHERE root_pub_hash = ? ORDER BY id"
        )))
        .bind(root_pub_hash)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_subscription).collect()
    }

    /// Every row in the store, for operator eyes (`comp list`).
    pub async fn list_all(&self) -> Result<Vec<Subscription>, StoreError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions ORDER BY root_pub_hash, id"
        )))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_subscription).collect()
    }

    /// Insert an active comp row (`until` = exclusive end, `None` = never).
    /// Semantics (duplicate refusal, hash validation) live in [`crate::comp`];
    /// this is the bare write.
    pub async fn insert_comp(
        &self,
        root_pub_hash: &str,
        until_unix: Option<i64>,
        now_unix: i64,
    ) -> Result<i64, StoreError> {
        let result = sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'comp', NULL, 'active', ?, ?, ?)",
        )
        .bind(root_pub_hash)
        .bind(until_unix)
        .bind(now_unix)
        .bind(now_unix)
        .execute(&self.pool)
        .await?;
        Ok(result.last_insert_rowid())
    }

    /// Bind an Apple transaction to a mesh root — the H5(a) rules, in ONE
    /// transaction.
    ///
    /// Three cases, and the third is the one that matters:
    ///
    /// 1. **No row for this transaction** ⇒ insert an active row, but ONLY on
    ///    `liveness == `[`FirstBindLiveness::Confirmed`]; otherwise
    ///    [`BindError::FirstBindNeedsRailConfirmation`], which asks the caller
    ///    to consult the rail and call again. See that type for why the
    ///    artifact cannot answer this on its own.
    /// 2. **A row exists for the SAME root** ⇒ a renewal or a re-submission of
    ///    the same purchase, judged by [`crate::appstore::order::next`]. Not a
    ///    rebind, so the counter does not move — and a LATER purchase, and only
    ///    that, RESETS it, which is what makes "≈3 per period" mean per period
    ///    without a fourth bookkeeping column. A copy of an earlier purchase
    ///    changes nothing: it would otherwise walk the expiry backwards, or
    ///    switch a refunded row on again.
    /// 3. **A row exists for a DIFFERENT root** ⇒ a REBIND. One Apple
    ///    transaction must entitle at most one mesh, so the prior row is
    ///    deactivated in the same transaction, its `rail_subscription_id` moved
    ///    to `superseded_rail_subscription_id` (freeing the UNIQUE constraint,
    ///    which is NULL-distinct), and a fresh active row inserted carrying an
    ///    incremented `rebind_count`.
    ///
    /// Rebinding is legitimate — a re-rooted fleet, a phone replacement — but
    /// it is also exactly how one $0 trial would be farmed across N meshes, so
    /// it is capped at [`MAX_REBINDS_PER_PERIOD`].
    ///
    /// `signed_date_ms` is Apple's own millisecond stamp. It orders the words on
    /// ONE purchase; the period's end orders the purchases (Apple retries out of
    /// order, and an old JWS can be re-presented with a fresh
    /// proof-of-possession).
    #[allow(clippy::too_many_arguments)]
    pub async fn bind_app_store_transaction(
        &self,
        root_pub_hash: &str,
        rail_subscription_id: &str,
        plan: &str,
        environment: &str,
        current_period_end: Option<i64>,
        signed_date_ms: i64,
        now_unix: i64,
        liveness: FirstBindLiveness,
    ) -> Result<BindOutcome, BindError> {
        // IMMEDIATE, not sqlx's default DEFERRED. A deferred transaction takes
        // its read snapshot at the SELECT below and only reaches for the write
        // lock at the UPDATE/INSERT — and if any other connection committed in
        // between, SQLite answers SQLITE_BUSY_SNAPSHOT (extended code 517) and
        // REFUSES to wait, because waiting cannot resolve an already-stale
        // snapshot. `busy_timeout` is powerless there, and the snapshot is
        // database-wide, so a write to a DIFFERENT row is enough. IMMEDIATE
        // takes the write lock at BEGIN, so the snapshot this read-decide-write
        // decides on is the one it writes against, and contention degrades to a
        // busy_timeout wait instead of a hard 500 on `/v1/subscribe`.
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(StoreError::from)?;

        let existing = sqlx::query(
            "SELECT id, root_pub_hash, status, rebind_count, last_event_signed_date, \
             current_period_end \
             FROM subscriptions WHERE rail = 'app_store' AND rail_subscription_id = ?",
        )
        .bind(rail_subscription_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(StoreError::from)?;

        let outcome = match existing {
            None => {
                // The first-bind guard, and it lives HERE for the reason the
                // finding exists: every other guard in this function is in the
                // `Some(row)` arm, comparing against a row, so a create had
                // none at all. The caller cannot be trusted to have checked —
                // it does not know it is a create until this SELECT says so.
                if liveness != FirstBindLiveness::Confirmed {
                    return Err(BindError::FirstBindNeedsRailConfirmation);
                }
                let id = sqlx::query(
                    "INSERT INTO subscriptions \
                     (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
                      plan, environment, last_event_signed_date, rebind_count, \
                      created_at, updated_at) \
                     VALUES (?, 'app_store', ?, 'active', ?, ?, ?, ?, 0, ?, ?)",
                )
                .bind(root_pub_hash)
                .bind(rail_subscription_id)
                .bind(current_period_end)
                .bind(plan)
                .bind(environment)
                .bind(signed_date_ms)
                .bind(now_unix)
                .bind(now_unix)
                .execute(&mut *tx)
                .await
                .map_err(StoreError::from)?
                .last_insert_rowid();
                BindOutcome::Created {
                    id,
                    current_period_end,
                }
            }
            Some(row) => {
                let prior_id: i64 = row.try_get("id").map_err(StoreError::from)?;
                let prior_root: String = row.try_get("root_pub_hash").map_err(StoreError::from)?;
                let prior_status_str: String = row.try_get("status").map_err(StoreError::from)?;
                let prior_status = SubscriptionStatus::parse(&prior_status_str).ok_or(
                    StoreError::UnknownDiscriminant {
                        id: prior_id,
                        column: "status",
                    },
                )?;
                let prior_rebinds: i64 = row.try_get("rebind_count").map_err(StoreError::from)?;
                let prior_signed: Option<i64> = row
                    .try_get("last_event_signed_date")
                    .map_err(StoreError::from)?;
                let prior_period: Option<i64> = row
                    .try_get("current_period_end")
                    .map_err(StoreError::from)?;

                // Judged ONCE, above the root-identity branch: where the
                // artifact stands is a property of the ARTIFACT, not of which
                // root presented it. The staleness guard used to live inside
                // the same-root arm alone, and the rebind arm read neither it
                // nor `status` — which is what let an archived pre-refund JWS
                // walk one paid subscription across unboundedly many meshes.
                let held = Held {
                    end: prior_period,
                    signed_ms: prior_signed,
                    active: prior_status == SubscriptionStatus::Active,
                    rebinds: prior_rebinds,
                };
                let word = Word {
                    says: Says::On,
                    end: current_period_end,
                    signed_ms: signed_date_ms,
                };
                let next = order::next(&held, &word);

                if prior_root == root_pub_hash {
                    // Same mesh: a renewal or a replayed purchase. An artifact
                    // that does not count is a no-op, never a backwards period
                    // move.
                    if let Some(next) = next {
                        sqlx::query(
                            "UPDATE subscriptions SET status = 'active', \
                             current_period_end = ?, plan = ?, environment = ?, \
                             last_event_signed_date = ?, rebind_count = ?, updated_at = ? \
                             WHERE id = ?",
                        )
                        .bind(next.end)
                        .bind(plan)
                        .bind(environment)
                        .bind(next.signed_ms)
                        .bind(next.rebinds)
                        .bind(now_unix)
                        .bind(prior_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(StoreError::from)?;
                        BindOutcome::Updated {
                            id: prior_id,
                            current_period_end: next.end,
                        }
                    } else {
                        BindOutcome::Unchanged {
                            id: prior_id,
                            current_period_end: prior_period,
                        }
                    }
                } else {
                    // --- REBIND: this transaction is moving to a DIFFERENT
                    // mesh. Three refusals, most specific first; every one of
                    // them writes NOTHING, because the transaction rolls back
                    // on drop.

                    // (1) An artifact that does not count may reconfirm a
                    //     binding but never move one. The refunded-artifact
                    //     replay dies here: REFUND leaves `rail_subscription_id`
                    //     in place (see `apply_notification`) and stamps the row
                    //     with the refund's own, later signedDate, so an archived
                    //     pre-refund JWS is stale by construction. So does an
                    //     earlier purchase's copy: a move would not use it up, and
                    //     replaying it would spend the holder's whole budget.
                    let Some(next) = next else {
                        return Err(BindError::RebindStaleArtifact {
                            signed_date_ms,
                            row_signed_date_ms: prior_signed.unwrap_or(i64::MIN),
                        });
                    };
                    // (2) A dead subscription has nothing to move. See the
                    //     variant's docs for why this is "inactive AND no later
                    //     purchase" rather than a blanket refusal.
                    if !held.active && order::place(&held, &word) != Place::Later {
                        return Err(BindError::RebindSubscriptionInactive { row_id: prior_id });
                    }
                    // (3) The H5(a) rate bound. LAST, so a replay is diagnosed
                    //     as a replay however much budget happens to be left —
                    //     the count in this refusal is a number the client acts
                    //     on, and it must mean what it says.
                    let rebind_count = prior_rebinds + 1;
                    if rebind_count > MAX_REBINDS_PER_PERIOD {
                        return Err(BindError::RebindRateExceeded {
                            rebind_count: prior_rebinds,
                        });
                    }
                    // Free the UNIQUE(rail, rail_subscription_id) slot by moving
                    // the id aside — NULL is distinct in SQL, so any number of
                    // superseded rows may coexist.
                    sqlx::query(
                        "UPDATE subscriptions SET status = 'inactive', \
                         rail_subscription_id = NULL, \
                         superseded_rail_subscription_id = ?, updated_at = ? \
                         WHERE id = ?",
                    )
                    .bind(rail_subscription_id)
                    .bind(now_unix)
                    .bind(prior_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(StoreError::from)?;

                    // `rebind_count` is NOT reset even when the artifact names a
                    // later purchase: resetting would let one artifact both
                    // spend and refund a rebind in a single call. The budget
                    // still refills per purchase, when a notice or the mesh's
                    // own copy brings a later one.
                    let id = sqlx::query(
                        "INSERT INTO subscriptions \
                         (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
                          plan, environment, last_event_signed_date, rebind_count, rebound_at, \
                          created_at, updated_at) \
                         VALUES (?, 'app_store', ?, 'active', ?, ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(root_pub_hash)
                    .bind(rail_subscription_id)
                    .bind(next.end)
                    .bind(plan)
                    .bind(environment)
                    .bind(next.signed_ms)
                    .bind(rebind_count)
                    .bind(now_unix)
                    .bind(now_unix)
                    .bind(now_unix)
                    .execute(&mut *tx)
                    .await
                    .map_err(StoreError::from)?
                    .last_insert_rowid();

                    BindOutcome::Rebound {
                        id,
                        rebind_count,
                        current_period_end: next.end,
                    }
                }
            }
        };

        tx.commit().await.map_err(StoreError::from)?;
        Ok(outcome)
    }

    /// Apply a verified Server Notification to the row it concerns
    /// (byzantion/10.4) — the decision itself is the pure
    /// [`crate::appstore::fold::fold`], this is the atomic read-decide-write
    /// around it.
    ///
    /// Reading the row INSIDE the transaction is what makes the fold's
    /// staleness guard hold: a row re-read after another delivery advanced it
    /// carries the newer `last_event_signed_date`, so the loser folds to
    /// `stale_event` instead of overwriting the winner.
    ///
    /// The lookup is scoped `rail = 'app_store'` — the rail can only ever reach
    /// rows it created, and never a comp grant.
    pub async fn apply_notification(
        &self,
        event: &NotificationEvent<'_>,
        now_unix: i64,
    ) -> Result<AppliedFold, StoreError> {
        // IMMEDIATE, for the reason spelled out on
        // [`Self::bind_app_store_transaction`] — and this is the path most
        // likely to interleave with it, since an Apple delivery can land
        // while a seat is binding the same subscription.
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        let existing = match event.original_transaction_id() {
            Some(id) => sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions \
                 WHERE rail = 'app_store' AND rail_subscription_id = ?"
            )))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .as_ref()
            .map(row_to_subscription)
            .transpose()?,
            None => None,
        };

        let (mutation, next) = decide(event, existing.as_ref());
        if let (Some(row), Some(next)) = (existing.as_ref(), next) {
            // The plan is the held purchase's: an event that brings a later
            // purchase brings its plan, also when that purchase is off, and
            // every other event leaves the plan alone. `rail_subscription_id`
            // is deliberately left in place on a deactivation too: only a
            // REBIND moves it aside, and a lapsed row keeps answering
            // `subscription_inactive` rather than `unknown_root` for as long
            // as it exists (the retention sweep deletes it 180 days after its
            // period ended).
            let plan = match &mutation {
                RowMutation::Renew { plan, .. } => Some(plan.as_str()),
                RowMutation::DeactivateLater { .. } => {
                    event.transaction.map(|t| t.product_id.as_str())
                }
                _ => None,
            };
            let status = if next.active {
                SubscriptionStatus::Active
            } else {
                SubscriptionStatus::Inactive
            };
            sqlx::query(
                "UPDATE subscriptions SET status = ?, current_period_end = ?, \
                 plan = COALESCE(?, plan), last_event_signed_date = ?, rebind_count = ?, \
                 updated_at = ? WHERE id = ?",
            )
            .bind(status.as_str())
            .bind(next.end)
            .bind(plan)
            .bind(next.signed_ms)
            .bind(next.rebinds)
            .bind(now_unix)
            .bind(row.id)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(AppliedFold { mutation })
    }

    /// Hard-delete a root's comp rows (comp rows carry no billing history —
    /// the operator is the record; app_store rows are never touched here),
    /// then empty the write-ahead log behind the delete, like every other
    /// delete in this store.
    pub async fn delete_comp_rows(&self, root_pub_hash: &str) -> Result<CompDelete, StoreError> {
        let result =
            sqlx::query("DELETE FROM subscriptions WHERE rail = 'comp' AND root_pub_hash = ?")
                .bind(root_pub_hash)
                .execute(&self.pool)
                .await?;
        Ok(CompDelete {
            rows: result.rows_affected(),
            wal_truncated: self.truncate_wal().await,
        })
    }

    /// Empty the write-ahead log, so the page images it holds from before a
    /// delete are gone too. `secure_delete` zeroes the database file only.
    ///
    /// Returns whether the log was emptied, and never fails its caller: it
    /// runs AFTER a delete has committed, so an error here must not turn a
    /// delete that happened into one that reads as failed. SQLite reports
    /// `busy` when a reader still holds the log after the busy timeout; that
    /// and a checkpoint error both return `false` (the error is logged), and
    /// nothing is lost but the truncation — every sweep runs this again.
    ///
    /// One at a time: SQLite answers a second checkpoint `busy` at once, with
    /// no busy timeout, and `serve` starts its two clean-ups together.
    pub(crate) async fn truncate_wal(&self) -> bool {
        let _turn = self.checkpoint.lock().await;
        let checkpoint = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .fetch_one(&self.pool)
            .await
            .and_then(|row| row.try_get::<i64, _>(0));
        match checkpoint {
            Ok(busy) => busy == 0,
            Err(error) => {
                tracing::warn!(%error, "the write-ahead log checkpoint failed");
                false
            }
        }
    }

    /// The retention sweep (owed/release-readiness/t13/67): delete every row
    /// [`retention`] judges due at `now`, on both rails.
    ///
    /// IMMEDIATE for the reason on [`Self::bind_app_store_transaction`]: the
    /// rows are judged on the snapshot they are deleted from, so a renewal
    /// that landed a moment earlier is judged on its NEW period.
    pub async fn sweep_ended_rows(&self, now_unix: i64) -> Result<SweepOutcome, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        // The NULL filter is not the rule (a row with no period end is `Keep`
        // there too); it only spares reading rows that can never be due.
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions \
             WHERE current_period_end IS NOT NULL"
        )))
        .fetch_all(&mut *tx)
        .await?;

        let mut outcome = SweepOutcome::default();
        for row in &rows {
            let row = row_to_subscription(row)?;
            match retention(
                row.rail,
                row.status,
                row.current_period_end,
                row.last_event_signed_date,
                now_unix,
            ) {
                Retention::Keep => {}
                Retention::HeldStillActive => outcome.held_still_active += 1,
                Retention::Delete => {
                    sqlx::query("DELETE FROM subscriptions WHERE id = ?")
                        .bind(row.id)
                        .execute(&mut *tx)
                        .await?;
                    match row.rail {
                        Rail::AppStore => outcome.deleted_app_store += 1,
                        Rail::Comp => outcome.deleted_comp += 1,
                    }
                }
            }
        }
        tx.commit().await?;
        outcome.wal_truncated = self.truncate_wal().await;
        Ok(outcome)
    }

    /// The rows a deletion request for one root reaches, that root's own first
    /// (`root delete` without `--yes` lists them). See [`request_rows`].
    pub async fn rows_for_deletion(
        &self,
        root_pub_hash: &str,
    ) -> Result<Vec<Subscription>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        request_rows(&mut conn, root_pub_hash).await
    }

    /// Delete every row a deletion request for one root reaches
    /// ([`request_rows`]): the root's rows on both rails, and every row under
    /// another root that holds the same Apple purchase — the operator's answer
    /// to a deletion request (`root delete`). The root's free relay
    /// registration goes with them; another root's is another mesh's and stays.
    ///
    /// Two kinds of row are deleted only if `allow` covers them: this root's
    /// that entitle at `now` ([`Subscription::active_at`]), and other roots'
    /// that are still marked active. If one is not covered, nothing is deleted
    /// at all. The rows are found, judged and deleted in one transaction, so a
    /// bind that lands in between cannot slip such a row past the refusal.
    pub async fn delete_root_rows(
        &self,
        root_pub_hash: &str,
        allow: LiveRows,
        now_unix: i64,
    ) -> Result<RootDelete, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows = request_rows(&mut tx, root_pub_hash).await?;
        let basic_live = sqlx::query(
            "SELECT 1 FROM basic_registrations WHERE root_pub_hash = ? AND expires_at > ?",
        )
        .bind(root_pub_hash)
        .bind(now_unix)
        .fetch_optional(&mut *tx)
        .await?
        .is_some();
        let (mut live, mut live_here) = (0, 0);
        let (mut other_roots, mut active_elsewhere) = (0, 0);
        for row in &rows {
            let live_now = row.active_at(now_unix);
            live += u64::from(live_now);
            if row.root_pub_hash == root_pub_hash {
                live_here += u64::from(live_now);
            } else {
                other_roots += 1;
                active_elsewhere += u64::from(row.status == SubscriptionStatus::Active);
            }
        }
        let refused_here = if allow.this_root { 0 } else { live_here };
        let refused_elsewhere = if allow.other_roots {
            0
        } else {
            active_elsewhere
        };
        let refused_basic = basic_live && !allow.this_root;
        if refused_here + refused_elsewhere > 0 || refused_basic {
            return Ok(RootDelete::Refused {
                this_root: refused_here,
                other_roots: refused_elsewhere,
                basic_registration: refused_basic,
            });
        }
        let mut deleted = 0;
        for row in &rows {
            deleted += sqlx::query("DELETE FROM subscriptions WHERE id = ?")
                .bind(row.id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
        }
        let basic = sqlx::query("DELETE FROM basic_registrations WHERE root_pub_hash = ?")
            .bind(root_pub_hash)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        tx.commit().await?;
        Ok(RootDelete::Deleted {
            rows: deleted,
            live,
            other_roots,
            basic_registration: basic > 0,
            wal_truncated: self.truncate_wal().await,
        })
    }
}

/// The rows a deletion request for `root_pub_hash` reaches: the root's rows on
/// both rails, then every `app_store` row under another root that holds an
/// Apple id one of them holds (t13/80).
///
/// A purchase moved between meshes leaves a row under each root it was bound
/// to, all holding its one Apple id: the current row in
/// `rail_subscription_id`, the earlier ones in
/// `superseded_rail_subscription_id`. A row holds exactly one of the two, so a
/// row found by its id brings no second id, and one level of matching reaches
/// the whole chain, from any root in it.
///
/// Not reached: another root's comp rows, which hold no Apple id, and another
/// purchase bound to another root, which nothing here ties to the requester.
async fn request_rows(
    conn: &mut SqliteConnection,
    root_pub_hash: &str,
) -> Result<Vec<Subscription>, StoreError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH held(apple_id) AS ( \
           SELECT rail_subscription_id FROM subscriptions \
            WHERE root_pub_hash = ?1 AND rail_subscription_id IS NOT NULL \
           UNION \
           SELECT superseded_rail_subscription_id FROM subscriptions \
            WHERE root_pub_hash = ?1 AND superseded_rail_subscription_id IS NOT NULL) \
         SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions \
          WHERE root_pub_hash = ?1 \
             OR (rail = 'app_store' \
                 AND (rail_subscription_id IN (SELECT apple_id FROM held) \
                      OR superseded_rail_subscription_id IN (SELECT apple_id FROM held))) \
          ORDER BY root_pub_hash <> ?1, id"
    )))
    .bind(root_pub_hash)
    .fetch_all(conn)
    .await?;
    rows.iter().map(row_to_subscription).collect()
}

/// Whether a root has a row that this deployment redeems for paid relays at
/// `now`: the condition under which `/v1/voucher` mints, read inside the
/// caller's transaction.
pub(crate) async fn paid_at(
    conn: &mut SqliteConnection,
    root_pub_hash: &str,
    now_unix: i64,
    policy: RedemptionPolicy,
) -> Result<bool, StoreError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions WHERE root_pub_hash = ?"
    )))
    .bind(root_pub_hash)
    .fetch_all(conn)
    .await?;
    for row in &rows {
        let row = row_to_subscription(row)?;
        let tier = redemption_tier(row.rail, row.plan.as_deref());
        if tier == Some(proxenos_mesh_cert::VOUCHER_TIER_PREMIUM)
            && row.redeemable_at(now_unix, policy)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[async_trait::async_trait]
impl SubscriptionRepo for SqliteSubscriptionRepo {
    async fn root_status(
        &self,
        root_pub_hash: &str,
        tier: u32,
        now_unix: i64,
        policy: RedemptionPolicy,
    ) -> Result<RootStatus, StoreError> {
        // The tier filter comes FIRST, before activity, scope or selection
        // (RT2-03). Filtering after selection would let an older row of
        // another plan be the one selected and hide a valid row of this tier.
        let all = self.rows_for_root(root_pub_hash).await?;
        // On either refusal: does an ACTIVE row's plan buy no tier at all (a
        // plan outside the table)? That is the operator's signal for a paying
        // customer the table does not list; a row of ANOTHER tier is not it.
        // Computed only when nothing redeems.
        let unredeemable = |all: &[Subscription]| {
            all.iter().any(|row| {
                row.active_at(now_unix) && redemption_tier(row.rail, row.plan.as_deref()).is_none()
            })
        };
        let rows: Vec<&Subscription> = all
            .iter()
            .filter(|row| redemption_tier(row.rail, row.plan.as_deref()) == Some(tier))
            .collect();
        if rows.is_empty() {
            return Ok(RootStatus::Unknown {
                unredeemable: unredeemable(&all),
            });
        }
        // A live row this deployment may not redeem is the case worth a line:
        // it is the sandbox->production flip on an un-wiped volume, and an
        // operator staring at an active row that mints nothing has no other way
        // to see why. Bounded by the rate limiter on the one route that calls
        // this.
        for row in &rows {
            if row.active_at(now_unix) && !policy.admits(row) {
                tracing::warn!(
                    recorded = row.environment.as_deref().unwrap_or("<none>"),
                    admitted = policy
                        .app_store_environment
                        .map_or("<rail unconfigured>", Environment::as_str),
                    "an active row is out of this deployment's redemption scope"
                );
            }
        }
        // Among the rows that redeem, the one entitled longest (an open-ended
        // comp row first), ties to the oldest. The voucher's tier, environment
        // and expiry clamp are all read from this one row.
        let selected = rows
            .into_iter()
            .filter(|row| row.redeemable_at(now_unix, policy))
            .min_by_key(|row| {
                (
                    std::cmp::Reverse(row.current_period_end.unwrap_or(i64::MAX)),
                    row.id,
                )
            })
            .cloned();
        match selected {
            Some(row) => Ok(RootStatus::Active(Box::new(row))),
            None => Ok(RootStatus::Inactive {
                unredeemable: unredeemable(&all),
            }),
        }
    }
}

fn row_to_subscription(row: &SqliteRow) -> Result<Subscription, StoreError> {
    let id: i64 = row.try_get("id")?;
    let rail_str: String = row.try_get("rail")?;
    let rail =
        Rail::parse(&rail_str).ok_or(StoreError::UnknownDiscriminant { id, column: "rail" })?;
    let status_str: String = row.try_get("status")?;
    let status = SubscriptionStatus::parse(&status_str).ok_or(StoreError::UnknownDiscriminant {
        id,
        column: "status",
    })?;
    Ok(Subscription {
        id,
        root_pub_hash: row.try_get("root_pub_hash")?,
        rail,
        rail_subscription_id: row.try_get("rail_subscription_id")?,
        status,
        current_period_end: row.try_get("current_period_end")?,
        rebind_count: row.try_get("rebind_count")?,
        rebound_at: row.try_get("rebound_at")?,
        plan: row.try_get("plan")?,
        environment: row.try_get("environment")?,
        last_event_signed_date: row.try_get("last_event_signed_date")?,
        superseded_rail_subscription_id: row.try_get("superseded_rail_subscription_id")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREMIUM: u32 = proxenos_mesh_cert::VOUCHER_TIER_PREMIUM;

    async fn temp_repo() -> (tempfile::TempDir, SqliteSubscriptionRepo) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let pool = open(&dir.path().join("test.db")).await.expect("open store");
        (dir, SqliteSubscriptionRepo::new(pool))
    }

    #[tokio::test]
    async fn fresh_root_is_unknown() {
        let (_dir, repo) = temp_repo().await;
        let status = repo
            .root_status(&"0".repeat(64), PREMIUM, 1_000, RedemptionPolicy::default())
            .await
            .expect("status");
        assert!(matches!(status, RootStatus::Unknown { .. }));
    }

    #[tokio::test]
    async fn comp_row_activates_and_dates_are_exclusive() {
        let (_dir, repo) = temp_repo().await;
        let hash = "a".repeat(64);
        repo.insert_comp(&hash, Some(2_000), 1_000)
            .await
            .expect("insert");

        // Strictly before the end: active.
        assert!(matches!(
            repo.root_status(&hash, PREMIUM, 1_999, RedemptionPolicy::default())
                .await
                .expect("status"),
            RootStatus::Active(_)
        ));
        // AT the end (exclusive bound): inactive, and distinguishable from unknown.
        assert!(matches!(
            repo.root_status(&hash, PREMIUM, 2_000, RedemptionPolicy::default())
                .await
                .expect("status"),
            RootStatus::Inactive { .. }
        ));
        // Open-ended comp never lapses.
        let hash2 = "b".repeat(64);
        repo.insert_comp(&hash2, None, 1_000).await.expect("insert");
        assert!(matches!(
            repo.root_status(&hash2, PREMIUM, i64::MAX - 1, RedemptionPolicy::default())
                .await
                .expect("status"),
            RootStatus::Active(_)
        ));
    }

    #[tokio::test]
    async fn h5a_unique_rail_subscription_id() {
        let (_dir, repo) = temp_repo().await;
        let insert_app_store = |sub_id: &'static str| {
            let pool = repo.pool().clone();
            async move {
                sqlx::query(
                    "INSERT INTO subscriptions \
                     (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
                      created_at, updated_at) \
                     VALUES (?, 'app_store', ?, 'active', NULL, 1, 1)",
                )
                .bind("c".repeat(64))
                .bind(sub_id)
                .execute(&pool)
                .await
            }
        };
        insert_app_store("txn-1").await.expect("first bind");
        // H5(a): one Apple transaction binds at most one row.
        insert_app_store("txn-1")
            .await
            .expect_err("duplicate rail id must refuse");
        // Comp rows (NULL rail id) coexist freely — NULL-distinct semantics.
        let hash = "d".repeat(64);
        repo.insert_comp(&hash, None, 1).await.expect("comp one");
        repo.delete_comp_rows(&hash).await.expect("clear");
        repo.insert_comp(&hash, None, 1).await.expect("comp again");
        repo.insert_comp(&"e".repeat(64), None, 1)
            .await
            .expect("another comp");
    }

    #[tokio::test]
    async fn rebind_bookkeeping_defaults_from_birth() {
        let (_dir, repo) = temp_repo().await;
        let hash = "f".repeat(64);
        repo.insert_comp(&hash, None, 42).await.expect("insert");
        let rows = repo.rows_for_root(&hash).await.expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rebind_count, 0);
        assert_eq!(rows[0].rebound_at, None);
        assert_eq!(rows[0].created_at, 42);
        assert_eq!(rows[0].rail, Rail::Comp);
        assert_eq!(rows[0].rail_subscription_id, None);
    }

    #[tokio::test]
    async fn unknown_discriminant_refuses_loudly() {
        let (_dir, repo) = temp_repo().await;
        // A future-vocabulary row (bypassing the CHECK via a direct PRAGMA-free
        // path is impossible — so simulate by widening: drop into raw SQL with
        // the CHECK satisfied but parse refusing is unreachable today. Assert
        // the CHECK itself instead: an out-of-vocabulary rail refuses at write.
        let result = sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'stripe', NULL, 'active', NULL, 1, 1)",
        )
        .bind("9".repeat(64))
        .execute(repo.pool())
        .await;
        result.expect_err("out-of-vocabulary rail must refuse at the CHECK");
    }

    /// Seed a bare app_store row directly — the two transaction-isolation tests
    /// below care only that two DISTINCT rows exist to write to.
    async fn seed_app_store_row(repo: &SqliteSubscriptionRepo, txn: &str, root: char) {
        sqlx::query(
            "INSERT INTO subscriptions \
             (root_pub_hash, rail, rail_subscription_id, status, current_period_end, \
              created_at, updated_at) \
             VALUES (?, 'app_store', ?, 'active', NULL, 1, 1)",
        )
        .bind(root.to_string().repeat(64))
        .bind(txn)
        .execute(repo.pool())
        .await
        .expect("seed");
    }

    /// Why the store begins IMMEDIATE (byzantion/10.4b). Deterministic
    /// interleave: A reads under a DEFERRED snapshot, B commits a write to a
    /// DIFFERENT row, and A's own write then dies with `SQLITE_BUSY_SNAPSHOT` —
    /// extended code 517, immediately rather than after a wait, because
    /// `busy_timeout` cannot rescue a snapshot another connection has already
    /// invalidated.
    ///
    /// This drives raw `pool.begin()` on purpose: it pins the HAZARD, not the
    /// store. Without it, someone "simplifying" `begin_with` back to `begin`
    /// would find the whole suite still green — the failure needs an
    /// interleaving no ordinary test creates.
    #[tokio::test]
    async fn a_deferred_read_decide_write_loses_its_snapshot() {
        let (_dir, repo) = temp_repo().await;
        seed_app_store_row(&repo, "txn-a", 'a').await;
        seed_app_store_row(&repo, "txn-b", 'b').await;

        // A: BEGIN DEFERRED, then read — the read snapshot starts here.
        let mut a = repo.pool().begin().await.expect("begin a");
        let row = sqlx::query("SELECT id FROM subscriptions WHERE rail_subscription_id = 'txn-a'")
            .fetch_one(&mut *a)
            .await
            .expect("a reads under its snapshot");
        let a_id: i64 = row.try_get("id").expect("id");

        // B: a whole competing write transaction on another pooled connection,
        // committed before A ever reaches for the write lock.
        let mut b = repo.pool().begin().await.expect("begin b");
        sqlx::query(
            "UPDATE subscriptions SET rebind_count = 1 WHERE rail_subscription_id = 'txn-b'",
        )
        .execute(&mut *b)
        .await
        .expect("b writes");
        b.commit().await.expect("b commits");

        // A's write now upgrades a stale snapshot. Note the row is a DIFFERENT
        // one from B's: the invalidation is database-wide, not row-level, which
        // is why row-disjoint callers are no defence.
        let err = sqlx::query("UPDATE subscriptions SET rebind_count = 1 WHERE id = ?")
            .bind(a_id)
            .execute(&mut *a)
            .await
            .expect_err("a deferred upgrade after a foreign commit must fail");
        let sqlx::Error::Database(db) = err else {
            panic!("expected a database error, got {err:?}");
        };
        assert_eq!(
            db.code().as_deref(),
            Some("517"),
            "SQLITE_BUSY_SNAPSHOT — the code busy_timeout cannot rescue"
        );
    }

    /// The fix, on the same interleave. An IMMEDIATE transaction takes the write
    /// lock at BEGIN, so nothing can invalidate the snapshot it decides on and
    /// its own write always lands; the competing writer waits at ITS begin,
    /// where the busy handler does work, and commits after.
    ///
    /// The ASSERTION is deterministic ("A never fails"); the interleaving is
    /// best-effort, because a test that had to WIN a race would be flaky.
    /// `yield_now` makes B's begin likely, never required.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_immediate_read_decide_write_keeps_its_snapshot() {
        let (_dir, repo) = temp_repo().await;
        seed_app_store_row(&repo, "txn-a", 'a').await;
        seed_app_store_row(&repo, "txn-b", 'b').await;

        let mut a = repo
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("begin a");
        let row = sqlx::query("SELECT id FROM subscriptions WHERE rail_subscription_id = 'txn-a'")
            .fetch_one(&mut *a)
            .await
            .expect("a reads under its snapshot");
        let a_id: i64 = row.try_get("id").expect("id");

        let pool = repo.pool().clone();
        let b = tokio::spawn(async move {
            let mut b = pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .expect("b waits for the write lock rather than failing");
            sqlx::query(
                "UPDATE subscriptions SET rebind_count = 1 WHERE rail_subscription_id = 'txn-b'",
            )
            .execute(&mut *b)
            .await
            .expect("b writes");
            b.commit().await.expect("b commits");
        });
        tokio::task::yield_now().await;

        sqlx::query("UPDATE subscriptions SET rebind_count = 1 WHERE id = ?")
            .bind(a_id)
            .execute(&mut *a)
            .await
            .expect("an IMMEDIATE transaction never loses its snapshot");
        a.commit().await.expect("a commits");
        b.await.expect("join");

        // Both landed: B serialized AFTER A rather than displacing it.
        let rows = repo
            .rows_for_root(&"a".repeat(64))
            .await
            .expect("rows for a");
        assert_eq!(rows[0].rebind_count, 1, "a's write committed");
        let rows = repo
            .rows_for_root(&"b".repeat(64))
            .await
            .expect("rows for b");
        assert_eq!(rows[0].rebind_count, 1, "b's write committed too");
    }

    /// The pool closes a connection only if it is still inside a transaction
    /// after its queued rollback has run: an ordinary transaction that is
    /// dropped, as every refusal's is, costs no connection.
    #[tokio::test]
    async fn a_dropped_transaction_keeps_its_connection() {
        let (_dir, repo) = temp_repo().await;
        let pool = repo.pool();
        let size = settled_size(pool).await;
        for round in 0..50 {
            drop(pool.begin_with("BEGIN IMMEDIATE").await.expect("begin"));
            assert_eq!(settled_size(pool).await, size, "round {round}");
        }
    }

    /// The other side: a connection given back with its transaction still open
    /// is closed, and the write lock is free again.
    #[tokio::test]
    async fn a_connection_given_back_inside_a_transaction_is_closed() {
        let (_dir, repo) = temp_repo().await;
        let pool = repo.pool();
        let size = settled_size(pool).await;
        let mut conn = pool.acquire().await.expect("a connection");
        // Forgotten, not dropped: a drop would queue the rollback.
        std::mem::forget(conn.begin_with("BEGIN IMMEDIATE").await.expect("begin"));
        drop(conn);
        assert_eq!(settled_size(pool).await, size - 1);
        pool.begin_with("BEGIN IMMEDIATE")
            .await
            .expect("the write lock is free");
    }

    /// The pool's size once every connection is idle: each one given back
    /// before is in the pool again, or closed.
    async fn settled_size(pool: &SqlitePool) -> u32 {
        let start = std::time::Instant::now();
        while pool.num_idle() != pool.size() as usize {
            assert!(start.elapsed().as_secs() < 10, "never idle");
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        pool.size()
    }

    /// The first-bind guard, at its own layer.
    ///
    /// The finding this closes was that every liveness guard in
    /// `bind_app_store_transaction` sat in the `Some(row)` arm, so a CREATE had
    /// none. The refusal therefore belongs to the store, not to whichever
    /// caller happens to be in front of it today.
    #[tokio::test]
    async fn a_first_bind_without_rail_confirmation_is_refused() {
        let (_dir, repo) = temp_repo().await;
        let err = repo
            .bind_app_store_transaction(
                &"a".repeat(64),
                "2000000000000001",
                "relay.monthly",
                "Sandbox",
                Some(2_000_000_000),
                1_000,
                1_000,
                FirstBindLiveness::NotConsulted,
            )
            .await
            .expect_err("a create with no rail confirmation must refuse");
        assert!(matches!(err, BindError::FirstBindNeedsRailConfirmation));
        assert!(
            repo.list_all().await.expect("rows").is_empty(),
            "the refusal writes nothing — the transaction rolls back on drop"
        );

        // And the SAME call with confirmation creates, so the guard is the one
        // thing standing between them.
        repo.bind_app_store_transaction(
            &"a".repeat(64),
            "2000000000000001",
            "relay.monthly",
            "Sandbox",
            Some(2_000_000_000),
            1_000,
            1_000,
            FirstBindLiveness::Confirmed,
        )
        .await
        .expect("a confirmed first bind creates");
        assert_eq!(repo.list_all().await.expect("rows").len(), 1);
    }

    /// The plan belongs to the purchase the row holds, like its period and its
    /// signing time: a later purchase brings it, also one that arrives refunded,
    /// and an earlier purchase's copy does not, whichever mesh presents it.
    #[tokio::test]
    async fn the_plan_is_the_held_purchases() {
        use crate::appstore::model::{NotificationPayload, TransactionPayload};

        let (_dir, repo) = temp_repo().await;
        let txn = "2000000000000001";
        let (first, second) = (2_000_000_000, 2_100_000_000);
        let bind = async |root: &str, signed_ms, liveness| {
            repo.bind_app_store_transaction(
                &root.repeat(64),
                txn,
                "plan.first",
                "Sandbox",
                Some(first),
                signed_ms,
                1_000,
                liveness,
            )
            .await
        };
        let notice = async |kind: &str, signed_ms, revocation_date| {
            let notification = NotificationPayload {
                notification_type: kind.to_string(),
                subtype: None,
                signed_date: signed_ms,
                data: None,
            };
            let transaction = TransactionPayload {
                bundle_id: "systems.proxenos.Example".to_string(),
                product_id: "plan.second".to_string(),
                original_transaction_id: txn.to_string(),
                transaction_id: "2000000000000002".to_string(),
                environment: "Sandbox".to_string(),
                signed_date: signed_ms,
                expires_date: Some(second * 1000),
                revocation_date,
            };
            let event = NotificationEvent {
                notification: &notification,
                transaction: Some(&transaction),
            };
            repo.apply_notification(&event, 1_000).await.expect("fold");
        };
        let holder = async || {
            let rows = repo.list_all().await.expect("rows");
            rows.into_iter()
                .find(|row| row.rail_subscription_id.as_deref() == Some(txn))
                .expect("one row holds the purchase")
        };

        bind("a", 1_000, FirstBindLiveness::Confirmed)
            .await
            .expect("first bind");
        // The second purchase's refund arrives first, then its reversal.
        notice("REFUND", 2_000, Some(2_000)).await;
        let row = holder().await;
        assert_eq!(row.status, SubscriptionStatus::Inactive);
        assert_eq!(row.plan.as_deref(), Some("plan.second"));
        notice("DID_RENEW", 3_000, None).await;
        let row = holder().await;
        assert_eq!(row.status, SubscriptionStatus::Active);
        assert_eq!(row.plan.as_deref(), Some("plan.second"));

        // The first purchase's copy changes nothing, though it is the newest word:
        // its own mesh is told so, and another mesh is refused.
        let kept = bind("a", 4_000, FirstBindLiveness::NotConsulted).await;
        assert!(matches!(kept, Ok(BindOutcome::Unchanged { .. })));
        let refused = bind("b", 4_000, FirstBindLiveness::NotConsulted).await;
        assert!(matches!(
            refused,
            Err(BindError::RebindStaleArtifact {
                signed_date_ms: 4_000,
                row_signed_date_ms: 3_000,
            })
        ));
        let row = holder().await;
        assert_eq!(row.root_pub_hash, "a".repeat(64));
        assert_eq!(row.current_period_end, Some(second));
        assert_eq!(row.last_event_signed_date, Some(3_000));
        assert_eq!(row.plan.as_deref(), Some("plan.second"));

        // A row without a signing time is no easier to move.
        sqlx::query("UPDATE subscriptions SET last_event_signed_date = NULL")
            .execute(&repo.pool)
            .await
            .expect("unstamp");
        let refused = bind("b", 4_000, FirstBindLiveness::NotConsulted).await;
        assert!(matches!(
            refused,
            Err(BindError::RebindStaleArtifact {
                row_signed_date_ms: i64::MIN,
                ..
            })
        ));
    }

    /// Smoke: concurrent binds on distinct transactions serialize rather than
    /// erroring.
    ///
    /// Deliberately NOT the P29 regression evidence — an earlier test of exactly
    /// this shape PASSED under the broken code, because racing tasks on distinct
    /// rows rarely produce the read-then-foreign-commit interleaving. The
    /// deterministic pair above carries the proof; this guards the real API.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_binds_serialize_rather_than_failing() {
        let (_dir, repo) = temp_repo().await;
        let mut tasks = Vec::new();
        for worker in 0..4u8 {
            let repo = repo.clone();
            tasks.push(tokio::spawn(async move {
                for round in 0..10u8 {
                    let root = format!("{worker:02x}{round:02x}{}", "0".repeat(60));
                    repo.bind_app_store_transaction(
                        &root,
                        &format!("txn-{worker}-{round}"),
                        "relay.monthly",
                        "Sandbox",
                        Some(2_000_000_000),
                        1_000,
                        1_000,
                        FirstBindLiveness::Confirmed,
                    )
                    .await
                    .expect("a concurrent bind must serialize, never fail");
                }
            }));
        }
        for task in tasks {
            task.await.expect("join");
        }
    }
}
