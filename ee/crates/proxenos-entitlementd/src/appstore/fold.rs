// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Folding an App Store Server Notification V2 into a subscription row
//! (byzantion/10.4).
//!
//! `/v1/subscribe` is how a row is BORN; this is how it stays true. Without the
//! fold a cancelled or refunded subscription would keep minting vouchers until
//! its last known `current_period_end` drifted past — up to a full billing
//! period of free relay transit per lapse.
//!
//! [`fold`] is deliberately **pure**: it takes a verified event plus the row as
//! it currently stands and returns what to write, touching neither the store nor
//! the clock. Everything subtle about this rail is an ordering or vocabulary
//! question, and both are far easier to get right — and to keep right — as a
//! table of cases than as branches interleaved with SQL.
//!
//! Three rules carry most of the weight, and each is the kind a later reader
//! will be tempted to "fix":
//!
//! 1. **The notification rail NEVER creates a row.** A notification carries no
//!    `root_pub_sec1`, so there is no mesh to bind a new subscription TO — only
//!    `/v1/subscribe`, which is handed the root key and a proof of possession,
//!    can create. An event for a transaction we have never seen is therefore a
//!    logged no-op, which also makes the `SUBSCRIBED`-before-subscribe delivery
//!    race harmless rather than a special case.
//! 2. **`DID_CHANGE_RENEWAL_STATUS` does not deactivate.** Turning auto-renew
//!    off is a statement about the NEXT period, not this one; the subscriber
//!    keeps what they paid for until `current_period_end`. "Cancellation stops
//!    minting" is realized by the `EXPIRED` that follows (≈5 minutes later under
//!    accelerated sandbox renewals, a month later in production). It CAN
//!    advance the period: its transaction is the subscription's latest, and
//!    when that names a later period than an ACTIVE row holds, the period is
//!    folded with the stamp (a stamp that would advance an active row is never
//!    stored without its period). On an INACTIVE row the same holds only while
//!    that later period was still running when Apple signed it: the subscriber
//!    lapsed and paid again, and the purchase notice has not arrived yet.
//! 3. **Ordering is by the transaction's own `signedDate`, and it governs what
//!    TAKES entitlement away — not what extends it.** Apple retries for days
//!    and does not guarantee order, so an `EXPIRED` delivered after a
//!    `DID_RENEW` must not deactivate a row that has since renewed. But a
//!    renewal is defined by the PERIOD it carries, so one that arrives late is
//!    applied when it advances the period on a still-LIVE row, writing
//!    `max(stored, incoming)` for the stamp so the guard never rewinds. A
//!    stale-but-advancing renewal is safe to apply; a stale deactivation is
//!    not, and a late renewal may never revive a row a REFUND already killed.
//!
//! On which `signedDate`: the row's `last_event_signed_date` is written by
//! [`crate::store::SqliteSubscriptionRepo::bind_app_store_transaction`] from the
//! **transaction** JWS's stamp, so the guard here compares the same artifact's
//! stamp. The notification envelope carries its own, slightly later
//! `signedDate`; mixing the two would compare stamps from different artifacts
//! and let a replay slip through on the difference.

use crate::appstore::model::{NotificationPayload, TransactionPayload};
use crate::store::{Rail, Subscription, SubscriptionStatus};

/// Apple's notification-type vocabulary, as the strings the rail acts on. Kept
/// as `&str` comparisons rather than an enum on purpose: an unrecognized type
/// must be *ignorable*, and a typed enum would turn one into a deserialization
/// failure — which would make Apple retry a notification we can never accept.
mod kind {
    pub const SUBSCRIBED: &str = "SUBSCRIBED";
    pub const DID_RENEW: &str = "DID_RENEW";
    pub const EXPIRED: &str = "EXPIRED";
    pub const DID_CHANGE_RENEWAL_STATUS: &str = "DID_CHANGE_RENEWAL_STATUS";
    pub const REFUND: &str = "REFUND";
    /// The wiring check Apple's `request-test-notification` endpoint produces.
    pub const TEST: &str = "TEST";
}

/// One notification, with both of its signed halves already through the H6
/// predicate ([`crate::appstore::jws::verify_apple_jws`]).
///
/// `transaction` is `None` exactly when the notification carried no
/// `signedTransactionInfo` — a `TEST`, or a future type that concerns no
/// specific transaction.
#[derive(Debug, Clone, Copy)]
pub struct NotificationEvent<'a> {
    /// The verified outer envelope.
    pub notification: &'a NotificationPayload,
    /// The verified nested transaction, when the notification carried one.
    pub transaction: Option<&'a TransactionPayload>,
}

impl NotificationEvent<'_> {
    /// The transaction id this event concerns, if any — the row lookup key.
    pub fn original_transaction_id(&self) -> Option<&str> {
        self.transaction.map(|t| t.original_transaction_id.as_str())
    }
}

/// What [`fold`] decided to write.
///
/// Every writing arm also stamps `last_event_signed_date`; that is what makes
/// the replay guard hold for deactivations as well as renewals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMutation {
    /// Write nothing. `reason` is a stable, append-only log/metric string.
    None {
        /// Why the event was not applied.
        reason: &'static str,
    },
    /// A period advance: the row becomes (or stays) active with a new end.
    ///
    /// This also resets `rebind_count`, which is what makes H5(a)'s "≈3 rebinds
    /// per period" mean *per period* without a fourth bookkeeping column. The
    /// reset is sound BECAUSE this variant is now emitted only on an advance: a
    /// newer event that advances nothing is a [`RowMutation::Touch`]. Do not
    /// move the advance test into the SQL — one writer deciding "advance" on a
    /// different rule from the other is a revenue drift.
    Renew {
        /// Exclusive upper bound, unix SECONDS (converted from Apple's ms).
        current_period_end: i64,
        /// Apple's `productId` for this period.
        plan: String,
        /// What `last_event_signed_date` must BECOME: `max(row's, this event's)`.
        ///
        /// A renewal applies on the strength of the PERIOD it carries, so it may
        /// legitimately arrive after a later event has already stamped the row.
        /// Writing this event's own stamp there would rewind the ordering guard
        /// and re-admit the deactivation it has already refused.
        /// [`RowMutation::Deactivate`] and [`RowMutation::Touch`] need no such
        /// field: they are emitted only for a strictly-newer artifact, so the
        /// event's own stamp already IS the max.
        last_event_signed_date: i64,
    },
    /// The row stops entitling now: `EXPIRED`, `REFUND`, or any revoked
    /// transaction.
    Deactivate,
    /// Record that the event was seen; leave status and period alone.
    Touch,
}

impl RowMutation {
    /// A stable label for logs and the route's response body.
    pub fn label(&self) -> &'static str {
        match self {
            Self::None { .. } => "ignored",
            Self::Renew { .. } => "renewed",
            Self::Deactivate => "deactivated",
            Self::Touch => "touched",
        }
    }
}

/// Decide what a verified notification does to the row it concerns.
///
/// `row` is the current state of the subscription carrying this event's
/// `originalTransactionId`, or `None` if no row holds it.
pub fn fold(event: &NotificationEvent, row: Option<&Subscription>) -> RowMutation {
    let notification_type = event.notification.notification_type.as_str();

    // A notification with no transaction concerns no row. TEST is called out
    // separately because it is an expected, healthy occurrence (the runbook's
    // pre-purchase wiring check), not an anomaly worth an alarming log line.
    let Some(transaction) = event.transaction else {
        return RowMutation::None {
            reason: if notification_type == kind::TEST {
                "test_notification"
            } else {
                "no_transaction"
            },
        };
    };

    // Rule 1: the rail never creates. See the module docs.
    let Some(row) = row else {
        return RowMutation::None {
            reason: "unknown_transaction",
        };
    };

    // Defense in depth above the `rail = 'app_store'` lookup predicate: a comp
    // grant is the operator's record and is never touched by a billing rail.
    if row.rail != Rail::AppStore {
        return RowMutation::None {
            reason: "not_an_app_store_row",
        };
    }

    // Rule 3, split. ORDERING and PERIOD ARITHMETIC are separate questions, the
    // way `bind_app_store_transaction` already separates them.
    //
    // Ordering governs every event that TAKES entitlement away — a stale
    // EXPIRED must never undo a renewal already folded. But a renewal is
    // defined by the PERIOD it carries, and Apple neither orders deliveries nor
    // gives up retrying for days: a DID_CHANGE_RENEWAL_STATUS that overtakes
    // the DID_RENEW it followed used to stamp the row and get that renewal
    // discarded as `stale_event`, lapsing a paying subscriber a full period
    // early with no self-healing path (the next event is the EXPIRED, which
    // only deactivates).
    let fresher = row
        .last_event_signed_date
        .is_none_or(|prior| transaction.signed_date > prior);
    // What the row's stamp becomes if this event writes: never a rewind.
    let stamp = row
        .last_event_signed_date
        .map_or(transaction.signed_date, |prior| {
            prior.max(transaction.signed_date)
        });
    let stale = || RowMutation::None {
        reason: "stale_event",
    };

    // A revoked transaction deactivates under ANY notification type — Apple can
    // report a refund through more than one shape, and none of them should be
    // able to leave a revoked transaction entitling. It is a deactivation, so
    // it obeys the strict guard like every other one.
    if transaction.revocation_date.is_some() {
        return if fresher {
            RowMutation::Deactivate
        } else {
            stale()
        };
    }

    match notification_type {
        // Both SUBSCRIBED subtypes (INITIAL_BUY, RESUBSCRIBE) take this arm: a
        // resubscribe reactivates the row exactly as a first purchase would
        // populate it, so the subtype is logged, never branched on.
        kind::SUBSCRIBED | kind::DID_RENEW => match transaction.expires_date {
            // An auto-renewable subscription always carries an expiry. Its
            // absence is fail-closed — the row keeps its old period and lapses
            // on schedule rather than being advanced to an unknown one.
            None => RowMutation::None {
                reason: "missing_expires_date",
            },
            Some(expires_ms) => {
                let current_period_end = expires_ms.div_euclid(1000);
                let advances = advances_past(row, current_period_end);
                let renew = || RowMutation::Renew {
                    current_period_end,
                    plan: transaction.product_id.clone(),
                    last_event_signed_date: stamp,
                };
                match (fresher, advances) {
                    // The ordinary renewal.
                    (true, true) => renew(),
                    // Newer, but it advances nothing — a re-delivered
                    // SUBSCRIBED, a plan change inside the period. Record the
                    // ordering and NOTHING else: this arm used to return Renew,
                    // whose `rebind_count = 0` refilled the H5(a) rebind budget
                    // for a caller who had just spent it, and whose verbatim
                    // period write could walk the expiry backwards.
                    (true, false) => RowMutation::Touch,
                    // Late, but it carries a LATER period than the row holds,
                    // on a row that is still LIVE. Apply it: `stamp` is the max,
                    // so the ordering guard does not rewind.
                    //
                    // The Active clause is load-bearing, not defensive. Renew
                    // sets `status = 'active'`; without it a DID_RENEW delivered
                    // AFTER the REFUND it predates would resurrect a refunded
                    // row and hand it a longer period than it ever had. Only the
                    // newest word on a row may change its STATUS.
                    (false, true) if row.status == SubscriptionStatus::Active => renew(),
                    (false, _) => stale(),
                }
            }
        },
        kind::EXPIRED | kind::REFUND => {
            if fresher {
                RowMutation::Deactivate
            } else {
                stale()
            }
        }
        // Rule 2: auto-renew off is about the NEXT period.
        //
        // But the transaction it carries is the subscription's LATEST one, so it
        // can name a period the row has not folded yet (the DID_RENEW it
        // followed is still in Apple's retries, or was lost). Stamping an ACTIVE
        // row without that period would leave a stamp dated after the row's own
        // period end on a subscription that is paid up — and the retention
        // sweep reads exactly that as "ended, by Apple's clock"
        // (`store::retention`). So on an active row a fresher event that
        // carries a later period folds the period too: no stamp that would
        // advance an active row is stored without the period its artifact
        // carries.
        //
        // An INACTIVE row is switched on only by a later period that was still
        // running when Apple signed the event: the subscriber paid again, and
        // the `SUBSCRIBED` that says so was overtaken (t13/76). Touching the
        // row instead would stamp it past that `SUBSCRIBED`, which would then
        // be stale, and the paid period would never be folded. "Running" is
        // judged by the event's own stamp, so no host clock decides it. A
        // refund cannot come back this way: a revoked transaction returned
        // above, and one signed before the refund is not fresher than the row.
        kind::DID_CHANGE_RENEWAL_STATUS => {
            let carried_later = transaction
                .expires_date
                .map(|expires_ms| expires_ms.div_euclid(1000))
                .filter(|end| advances_past(row, *end));
            let signed_at = transaction.signed_date.div_euclid(1000);
            match (fresher, carried_later) {
                (true, Some(current_period_end))
                    if row.status == SubscriptionStatus::Active
                        || signed_at < current_period_end =>
                {
                    RowMutation::Renew {
                        current_period_end,
                        plan: transaction.product_id.clone(),
                        last_event_signed_date: stamp,
                    }
                }
                (true, _) => RowMutation::Touch,
                (false, _) => stale(),
            }
        }
        _ => RowMutation::None {
            reason: "unhandled_type",
        },
    }
}

/// Does a period ending at `end` advance past the one `row` holds?
///
/// The SAME rule as `store::period_advances`, and the fold's one copy of it.
/// The two must agree: one writer resetting the rebind budget on a different
/// notion of "advance" than the other is a revenue drift.
fn advances_past(row: &Subscription, end: i64) -> bool {
    row.current_period_end.is_none_or(|prior| end > prior)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNED_MS: i64 = 1_750_000_000_000;
    const EXPIRES_MS: i64 = 1_760_000_000_000;

    fn notification(notification_type: &str, subtype: Option<&str>) -> NotificationPayload {
        NotificationPayload {
            notification_type: notification_type.to_string(),
            subtype: subtype.map(str::to_string),
            signed_date: SIGNED_MS,
            data: None,
        }
    }

    fn transaction(signed_ms: i64) -> TransactionPayload {
        TransactionPayload {
            bundle_id: "systems.proxenos.Example".to_string(),
            product_id: "relay.monthly".to_string(),
            original_transaction_id: "2000000000000001".to_string(),
            transaction_id: "2000000000000002".to_string(),
            environment: "Sandbox".to_string(),
            signed_date: signed_ms,
            expires_date: Some(EXPIRES_MS),
            revocation_date: None,
        }
    }

    fn row(last_event_signed_date: Option<i64>) -> Subscription {
        Subscription {
            id: 1,
            root_pub_hash: "a".repeat(64),
            rail: Rail::AppStore,
            rail_subscription_id: Some("2000000000000001".to_string()),
            status: SubscriptionStatus::Active,
            current_period_end: Some(1_755_000_000),
            rebind_count: 0,
            rebound_at: None,
            plan: Some("relay.monthly".to_string()),
            environment: Some("Sandbox".to_string()),
            last_event_signed_date,
            superseded_rail_subscription_id: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    /// The decision table, one row per (type, subtype) Apple sends us.
    #[test]
    fn the_event_table_decides_correctly() {
        let existing = row(Some(SIGNED_MS - 1));
        let txn = transaction(SIGNED_MS);
        let case = |ty: &str, subtype: Option<&str>| {
            let n = notification(ty, subtype);
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            )
        };

        let renewed = RowMutation::Renew {
            current_period_end: EXPIRES_MS / 1000,
            plan: "relay.monthly".to_string(),
            // Fresher than the row's stamp, so the max is this event's own.
            last_event_signed_date: SIGNED_MS,
        };
        assert_eq!(case("SUBSCRIBED", Some("INITIAL_BUY")), renewed);
        assert_eq!(case("SUBSCRIBED", Some("RESUBSCRIBE")), renewed);
        assert_eq!(case("DID_RENEW", None), renewed);
        assert_eq!(case("EXPIRED", Some("VOLUNTARY")), RowMutation::Deactivate);
        assert_eq!(case("REFUND", None), RowMutation::Deactivate);
        assert_eq!(
            case("CONSUMPTION_REQUEST", None),
            RowMutation::None {
                reason: "unhandled_type"
            }
        );
    }

    /// The rule most likely to be "corrected" wrongly by a later reader:
    /// turning auto-renew off must NOT end the period the subscriber paid for.
    #[test]
    fn auto_renew_disabled_does_not_deactivate() {
        let existing = row(Some(SIGNED_MS - 1));
        // The transaction names the period the row already holds.
        let mut txn = transaction(SIGNED_MS);
        txn.expires_date = existing.current_period_end.map(|end| end * 1000);
        let n = notification("DID_CHANGE_RENEWAL_STATUS", Some("AUTO_RENEW_DISABLED"));
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            ),
            RowMutation::Touch,
            "cancellation is realized by the later EXPIRED, never here"
        );
    }

    /// A renewal-status change carries the subscription's LATEST transaction.
    /// When that names a later period than an ACTIVE row holds (the `DID_RENEW`
    /// it followed has not been folded), the period is folded with the stamp:
    /// a stamp that would advance the row is never stored without the period
    /// its artifact carries, which is what the retention sweep's hold relies on. It still never
    /// deactivates, and a stale one still writes nothing.
    #[test]
    fn a_status_change_carrying_a_later_period_folds_the_period() {
        let n = notification("DID_CHANGE_RENEWAL_STATUS", Some("AUTO_RENEW_DISABLED"));
        let txn = transaction(SIGNED_MS); // expires EXPIRES_MS, past the row's period
        let decide = |existing: &Subscription| {
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(existing),
            )
        };
        let folded = RowMutation::Renew {
            current_period_end: EXPIRES_MS / 1000,
            plan: "relay.monthly".to_string(),
            last_event_signed_date: SIGNED_MS,
        };

        let behind = row(Some(SIGNED_MS - 1));
        assert!(behind.current_period_end < Some(EXPIRES_MS / 1000));
        assert_eq!(decide(&behind), folded);

        // Not newer than what the row folded: nothing is written, no stamp.
        assert_eq!(
            decide(&row(Some(SIGNED_MS))),
            RowMutation::None {
                reason: "stale_event"
            }
        );

        // One second short of an advance is not an advance.
        let mut level = row(Some(SIGNED_MS - 1));
        level.current_period_end = Some(EXPIRES_MS / 1000);
        assert_eq!(decide(&level), RowMutation::Touch);
    }

    /// An INACTIVE row: a status change switches it on only for a later period
    /// that was still running when Apple signed the event (t13/76). The bound
    /// is exclusive, as everywhere: a period ending in the signing second has
    /// ended.
    #[test]
    fn a_status_change_revives_a_lapsed_row_only_for_a_running_later_period() {
        let n = notification("DID_CHANGE_RENEWAL_STATUS", Some("AUTO_RENEW_DISABLED"));
        let signed_s = SIGNED_MS / 1000;
        let held = signed_s - 1_000;
        let renewed_to = |end: i64| RowMutation::Renew {
            current_period_end: end,
            plan: "relay.monthly".to_string(),
            last_event_signed_date: SIGNED_MS,
        };
        let stale = RowMutation::None {
            reason: "stale_event",
        };
        for (what, row_stamp, end, expected) in [
            (
                "a later period, running",
                SIGNED_MS - 1,
                EXPIRES_MS / 1000,
                renewed_to(EXPIRES_MS / 1000),
            ),
            (
                "a later period with one second left",
                SIGNED_MS - 1,
                signed_s + 1,
                renewed_to(signed_s + 1),
            ),
            (
                "a later period ending in the signing second",
                SIGNED_MS - 1,
                signed_s,
                RowMutation::Touch,
            ),
            (
                "a later period already over",
                SIGNED_MS - 1,
                held + 1,
                RowMutation::Touch,
            ),
            (
                "the period the row holds",
                SIGNED_MS - 1,
                held,
                RowMutation::Touch,
            ),
            (
                "a running period, but not fresher",
                SIGNED_MS,
                EXPIRES_MS / 1000,
                stale,
            ),
        ] {
            let mut lapsed = row(Some(row_stamp));
            lapsed.status = SubscriptionStatus::Inactive;
            lapsed.current_period_end = Some(held);
            let mut txn = transaction(SIGNED_MS);
            txn.expires_date = Some(end * 1000);
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &n,
                        transaction: Some(&txn),
                    },
                    Some(&lapsed),
                ),
                expected,
                "{what}"
            );
        }
    }

    /// A status change does not undo a refund. It carries the revoked
    /// transaction, or was signed before the refund, or names no later period
    /// than the refunded one. Only a new purchase, a later period Apple signed
    /// after the refund, switches the row on.
    #[test]
    fn a_status_change_does_not_undo_a_refund() {
        let n = notification("DID_CHANGE_RENEWAL_STATUS", Some("AUTO_RENEW_DISABLED"));
        let mut refunded = row(Some(SIGNED_MS));
        refunded.status = SubscriptionStatus::Inactive;
        let held = refunded.current_period_end.expect("period");
        let decide = |txn: &TransactionPayload| {
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(txn),
                },
                Some(&refunded),
            )
        };

        let mut revoked = transaction(SIGNED_MS + 1);
        revoked.revocation_date = Some(SIGNED_MS);
        assert_eq!(decide(&revoked), RowMutation::Deactivate);

        assert_eq!(
            decide(&transaction(SIGNED_MS - 1)),
            RowMutation::None {
                reason: "stale_event"
            }
        );

        let mut same_period = transaction(SIGNED_MS + 1);
        same_period.expires_date = Some(held * 1000);
        assert!(SIGNED_MS / 1000 < held, "the refunded period still runs");
        assert_eq!(decide(&same_period), RowMutation::Touch);

        assert!(matches!(
            decide(&transaction(SIGNED_MS + 1)),
            RowMutation::Renew { .. }
        ));
    }

    /// A refund is immediate — unlike a cancellation, there is no paid-for
    /// remainder to honour.
    #[test]
    fn a_refund_deactivates_immediately() {
        let existing = row(Some(SIGNED_MS - 1));
        let n = notification("REFUND", None);
        let txn = transaction(SIGNED_MS);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            ),
            RowMutation::Deactivate
        );

        // And a revoked transaction deactivates under any type at all — even a
        // DID_RENEW that would otherwise have advanced the period.
        let mut revoked = transaction(SIGNED_MS);
        revoked.revocation_date = Some(SIGNED_MS);
        let renew = notification("DID_RENEW", None);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &renew,
                    transaction: Some(&revoked),
                },
                Some(&existing),
            ),
            RowMutation::Deactivate
        );
    }

    /// Apple retries for days, unordered: a stale EXPIRED must not undo a
    /// renewal that has already been folded.
    ///
    /// It drives EXPIRED, and that scope is the whole design — the guard is
    /// relaxed for `SUBSCRIBED`/`DID_RENEW`, never for anything that takes
    /// entitlement away. See `only_a_renewal_may_arrive_out_of_order` for the
    /// boundary and `a_late_but_advancing_renewal_still_applies` for the
    /// relaxation itself.
    #[test]
    fn a_stale_event_is_ignored() {
        let existing = row(Some(SIGNED_MS));
        let stale = notification("EXPIRED", None);

        for signed in [SIGNED_MS - 1, SIGNED_MS] {
            let txn = transaction(signed);
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &stale,
                        transaction: Some(&txn),
                    },
                    Some(&existing),
                ),
                RowMutation::None {
                    reason: "stale_event"
                },
                "equal stamps are replays too, not just older ones"
            );
        }

        // One millisecond newer is enough — the guard is strict, not fuzzy.
        let fresh = transaction(SIGNED_MS + 1);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &stale,
                    transaction: Some(&fresh),
                },
                Some(&existing),
            ),
            RowMutation::Deactivate
        );
    }

    /// Rule 1: the rail never creates a row, so the SUBSCRIBED-before-subscribe
    /// delivery race resolves itself.
    #[test]
    fn an_unknown_transaction_is_a_no_op() {
        let n = notification("SUBSCRIBED", Some("INITIAL_BUY"));
        let txn = transaction(SIGNED_MS);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                None,
            ),
            RowMutation::None {
                reason: "unknown_transaction"
            }
        );
    }

    /// A comp grant is the operator's record; no billing rail may mutate it.
    #[test]
    fn a_comp_row_is_never_touched_by_the_rail() {
        let mut comp = row(None);
        comp.rail = Rail::Comp;
        comp.rail_subscription_id = None;
        let n = notification("EXPIRED", None);
        let txn = transaction(SIGNED_MS);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&comp),
            ),
            RowMutation::None {
                reason: "not_an_app_store_row"
            }
        );
    }

    /// A TEST notification is the healthy wiring check, distinguished from a
    /// genuinely malformed transaction-less event.
    #[test]
    fn transaction_less_notifications_are_distinguished() {
        let test = notification("TEST", None);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &test,
                    transaction: None,
                },
                None,
            ),
            RowMutation::None {
                reason: "test_notification"
            }
        );

        let odd = notification("DID_RENEW", None);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &odd,
                    transaction: None,
                },
                None,
            ),
            RowMutation::None {
                reason: "no_transaction"
            }
        );
    }

    /// Fail-closed: an advance with no expiry leaves the row on its known
    /// period rather than extending it to an unknown one.
    #[test]
    fn a_renewal_without_an_expiry_is_refused() {
        let existing = row(Some(SIGNED_MS - 1));
        let mut txn = transaction(SIGNED_MS);
        txn.expires_date = None;
        let n = notification("DID_RENEW", None);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            ),
            RowMutation::None {
                reason: "missing_expires_date"
            }
        );
    }

    /// A row that has never folded an event (bound but never renewed) accepts
    /// the first one that arrives.
    #[test]
    fn a_row_with_no_prior_stamp_accepts_any_event() {
        let existing = row(None);
        let n = notification("DID_RENEW", None);
        let txn = transaction(1);
        assert!(matches!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            ),
            RowMutation::Renew { .. }
        ));
    }

    #[test]
    fn labels_are_stable_and_distinct() {
        let labels = [
            RowMutation::None { reason: "x" }.label(),
            RowMutation::Renew {
                current_period_end: 1,
                plan: String::new(),
                last_event_signed_date: 1,
            }
            .label(),
            RowMutation::Deactivate.label(),
            RowMutation::Touch.label(),
        ];
        assert_eq!(labels, ["ignored", "renewed", "deactivated", "touched"]);
    }

    /// Rule 3's relaxation: a renewal is defined by the PERIOD it carries, so
    /// one that Apple delivers out of order still applies.
    ///
    /// The scenario: a `DID_CHANGE_RENEWAL_STATUS` at S2 overtakes the
    /// `DID_RENEW` at S1 it followed. Before this, the Touch stamped the row and
    /// the renewal was then discarded as `stale_event` — the row kept its old
    /// period, lapsed a full period early, and had no self-healing path, because
    /// the next event is the EXPIRED, which only deactivates.
    #[test]
    fn a_late_but_advancing_renewal_still_applies() {
        let existing = row(Some(SIGNED_MS));
        let late = transaction(SIGNED_MS - 5);
        let n = notification("DID_RENEW", None);
        let outcome = fold(
            &NotificationEvent {
                notification: &n,
                transaction: Some(&late),
            },
            Some(&existing),
        );
        assert_eq!(
            outcome,
            RowMutation::Renew {
                current_period_end: EXPIRES_MS / 1000,
                plan: "relay.monthly".to_string(),
                // The MAX, not this event's own: writing S1 here would rewind
                // the guard and re-admit a deactivation the row already refused.
                last_event_signed_date: SIGNED_MS,
            }
        );
    }

    /// The guard on the guard. Renew writes `status = 'active'`, so admitting a
    /// late renewal unconditionally would let a `DID_RENEW` delivered AFTER the
    /// `REFUND` it predates resurrect a refunded row — and hand it a longer
    /// period than it ever had. Only the newest word on a row may change its
    /// status.
    #[test]
    fn a_late_renewal_cannot_revive_a_deactivated_row() {
        let mut refunded = row(Some(SIGNED_MS));
        refunded.status = SubscriptionStatus::Inactive;
        let late = transaction(SIGNED_MS - 5);
        let n = notification("DID_RENEW", None);
        assert_eq!(
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&late),
                },
                Some(&refunded),
            ),
            RowMutation::None {
                reason: "stale_event"
            }
        );
    }

    /// A newer event that advances nothing records the ordering and NOTHING
    /// else. This arm used to return Renew, whose `rebind_count = 0` refilled
    /// the H5(a) rebind budget for a caller who had just spent it, and whose
    /// verbatim period write could walk the expiry backwards.
    #[test]
    fn a_newer_renewal_that_advances_nothing_only_touches() {
        let existing = row(Some(SIGNED_MS - 1));
        for expires in [
            existing.current_period_end.expect("period") * 1000, // equal
            (existing.current_period_end.expect("period") - 1_000) * 1000, // earlier
        ] {
            let mut txn = transaction(SIGNED_MS);
            txn.expires_date = Some(expires);
            let n = notification("DID_RENEW", None);
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &n,
                        transaction: Some(&txn),
                    },
                    Some(&existing),
                ),
                RowMutation::Touch,
                "expires {expires}"
            );
        }
    }

    /// The relaxation's boundary, in one place: ONLY a renewal may arrive out of
    /// order. Everything that takes entitlement away still obeys the strict
    /// guard, which is what stops a stale EXPIRED undoing a renewal already
    /// folded.
    #[test]
    fn only_a_renewal_may_arrive_out_of_order() {
        let existing = row(Some(SIGNED_MS));
        let stale_txn = transaction(SIGNED_MS - 5);
        let mut revoked = transaction(SIGNED_MS - 5);
        revoked.revocation_date = Some(SIGNED_MS - 5);
        for (ty, txn) in [
            ("EXPIRED", &stale_txn),
            ("REFUND", &stale_txn),
            ("DID_CHANGE_RENEWAL_STATUS", &stale_txn),
            // A revoked transaction short-circuits above the type dispatch — it
            // is a deactivation, so it obeys the guard like every other one.
            ("DID_RENEW", &revoked),
        ] {
            let n = notification(ty, None);
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &n,
                        transaction: Some(txn),
                    },
                    Some(&existing),
                ),
                RowMutation::None {
                    reason: "stale_event"
                },
                "{ty}"
            );
        }
    }
}
