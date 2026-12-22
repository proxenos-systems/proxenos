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
//! Which event counts is [`crate::appstore::order`]'s rule, shared with the bind
//! path. Two rules are this rail's own, and each is the kind a later reader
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
//!    accelerated sandbox renewals, a month later in production). It CAN bring
//!    a later purchase: its transaction is the subscription's latest, and may
//!    be the first the service hears of a renewal.
//!
//! On which `signedDate`: the row's `last_event_signed_date` is written by
//! [`crate::store::SqliteSubscriptionRepo::bind_app_store_transaction`] from the
//! **transaction** JWS's stamp, so the guard here compares the same artifact's
//! stamp. The notification envelope carries its own, slightly later
//! `signedDate`; mixing the two would compare stamps from different artifacts
//! and let a replay slip through on the difference.

use crate::appstore::model::{NotificationPayload, TransactionPayload};
use crate::appstore::order::{self, Held, Place, Says, Word};
use crate::store::{Rail, Subscription};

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

/// What [`fold`] decided to write, by the word it answers with.
///
/// Every writing arm also stores the time Apple signed the event's transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMutation {
    /// Write nothing. `reason` is a stable, append-only log/metric string.
    None {
        /// Why the event was not applied.
        reason: &'static str,
    },
    /// A later purchase, running: the row becomes (or stays) active on it.
    ///
    /// This also resets `rebind_count`, which is what makes H5(a)'s "≈3 rebinds
    /// per period" mean *per period*. An event that is newer and names no later
    /// purchase never does: that is [`RowMutation::Touch`] or
    /// [`RowMutation::Revive`].
    Renew {
        /// Exclusive upper bound, unix SECONDS (converted from Apple's ms).
        current_period_end: i64,
        /// Apple's `productId` for this period.
        plan: String,
        /// When Apple signed this event's transaction. It can be EARLIER than
        /// the time the row held, which was about the purchase before.
        last_event_signed_date: i64,
    },
    /// A purchase notice for the held period on a row that was off, newer than
    /// what switched it off: the row is on again, and nothing else moves.
    Revive,
    /// The row stops entitling now: `EXPIRED`, `REFUND`, or any revoked
    /// transaction, for the purchase the row holds.
    Deactivate,
    /// The same for a LATER purchase, whose renewal has not been folded. The row
    /// takes that purchase as it goes inactive, so the renewal has nothing left
    /// to switch on when it arrives.
    DeactivateLater {
        /// Exclusive upper bound of that purchase, unix SECONDS.
        current_period_end: i64,
    },
    /// Record that the event was seen; leave status and period alone.
    Touch,
}

impl RowMutation {
    /// A stable label for logs and the route's response body.
    pub fn label(&self) -> &'static str {
        match self {
            Self::None { .. } => "ignored",
            Self::Renew { .. } => "renewed",
            Self::Deactivate | Self::DeactivateLater { .. } => "deactivated",
            Self::Revive => "revived",
            Self::Touch => "touched",
        }
    }
}

/// Decide what a verified notification does to the row it concerns.
///
/// `row` is the current state of the subscription carrying this event's
/// `originalTransactionId`, or `None` if no row holds it.
pub fn fold(event: &NotificationEvent, row: Option<&Subscription>) -> RowMutation {
    decide(event, row).0
}

/// [`fold`], with what the row then holds: `Some` exactly when there is
/// something to write.
pub(crate) fn decide(
    event: &NotificationEvent,
    row: Option<&Subscription>,
) -> (RowMutation, Option<Held>) {
    let ignore = |reason| (RowMutation::None { reason }, None);
    let notification_type = event.notification.notification_type.as_str();

    // A notification with no transaction concerns no row. TEST is called out
    // separately because it is an expected, healthy occurrence (the runbook's
    // pre-purchase wiring check), not an anomaly worth an alarming log line.
    let Some(transaction) = event.transaction else {
        return ignore(if notification_type == kind::TEST {
            "test_notification"
        } else {
            "no_transaction"
        });
    };

    // Rule 1: the rail never creates. See the module docs.
    let Some(row) = row else {
        return ignore("unknown_transaction");
    };

    // Defense in depth above the `rail = 'app_store'` lookup predicate: a comp
    // grant is the operator's record and is never touched by a billing rail.
    if row.rail != Rail::AppStore {
        return ignore("not_an_app_store_row");
    }

    let end = transaction
        .expires_date
        .map(|expires_ms| expires_ms.div_euclid(1000));
    // A revoked transaction deactivates under ANY notification type — Apple can
    // report a refund through more than one shape, and none of them should be
    // able to leave a revoked transaction entitling.
    let says = if transaction.revocation_date.is_some() {
        Says::Off
    } else {
        match notification_type {
            // Both SUBSCRIBED subtypes (INITIAL_BUY, RESUBSCRIBE) take this arm:
            // a resubscribe reactivates the row exactly as a first purchase
            // would populate it, so the subtype is logged, never branched on.
            //
            // An auto-renewable subscription always carries an expiry. Its
            // absence is fail-closed — the row keeps its old period and lapses
            // on schedule rather than being advanced to an unknown one.
            kind::SUBSCRIBED | kind::DID_RENEW if end.is_none() => {
                return ignore("missing_expires_date");
            }
            kind::SUBSCRIBED | kind::DID_RENEW => Says::On,
            kind::EXPIRED | kind::REFUND => Says::Off,
            // Rule 2: auto-renew off is about the NEXT period.
            kind::DID_CHANGE_RENEWAL_STATUS => Says::RenewalStatus,
            _ => return ignore("unhandled_type"),
        }
    };

    let held = row.held();
    let word = Word {
        says,
        end,
        signed_ms: transaction.signed_date,
    };
    let Some(next) = order::next(&held, &word) else {
        return ignore("stale_event");
    };
    let later = match order::place(&held, &word) {
        Place::Later => next.end,
        _ => None,
    };
    let mutation = match (later, next.active) {
        (Some(current_period_end), true) => RowMutation::Renew {
            current_period_end,
            plan: transaction.product_id.clone(),
            last_event_signed_date: transaction.signed_date,
        },
        (Some(current_period_end), false) => RowMutation::DeactivateLater { current_period_end },
        (None, true) if !held.active => RowMutation::Revive,
        (None, false) if says == Says::Off => RowMutation::Deactivate,
        (None, _) => RowMutation::Touch,
    };
    (mutation, Some(next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SubscriptionStatus;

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
            last_event_signed_date: SIGNED_MS,
        };
        assert_eq!(case("SUBSCRIBED", Some("INITIAL_BUY")), renewed);
        assert_eq!(case("SUBSCRIBED", Some("RESUBSCRIBE")), renewed);
        assert_eq!(case("DID_RENEW", None), renewed);
        // The transaction names a later period than the row's, so the row takes
        // that period as it goes off.
        let ended = RowMutation::DeactivateLater {
            current_period_end: EXPIRES_MS / 1000,
        };
        assert_eq!(case("EXPIRED", Some("VOLUNTARY")), ended);
        assert_eq!(case("REFUND", None), ended);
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
    /// a stamp is never stored without the period its artifact carries, which is
    /// what the retention sweep's hold relies on. It still never deactivates,
    /// and a stale one still writes nothing.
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

        // The row's stamp is about the period before, so it does not matter
        // that this event is no newer.
        assert_eq!(decide(&row(Some(SIGNED_MS))), folded);

        // One second short of an advance is not an advance.
        let mut level = row(Some(SIGNED_MS - 1));
        level.current_period_end = Some(EXPIRES_MS / 1000);
        assert_eq!(decide(&level), RowMutation::Touch);

        // Not newer than the row's word on the same period: nothing is
        // written, no stamp.
        level.last_event_signed_date = Some(SIGNED_MS);
        assert_eq!(
            decide(&level),
            RowMutation::None {
                reason: "stale_event"
            }
        );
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
                stale.clone(),
            ),
            (
                "a later period already over",
                SIGNED_MS - 1,
                held + 1,
                stale.clone(),
            ),
            (
                "the period the row holds",
                SIGNED_MS - 1,
                held,
                RowMutation::Touch,
            ),
            (
                "a later period, running, whatever the row's stamp says of the old one",
                SIGNED_MS + 1,
                EXPIRES_MS / 1000,
                renewed_to(EXPIRES_MS / 1000),
            ),
            (
                "the period the row holds, not newer",
                SIGNED_MS,
                held,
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
    /// transaction, or names no later period than the refunded one. Only a later
    /// period than that switches the row on.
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
        assert_eq!(
            decide(&revoked),
            RowMutation::DeactivateLater {
                current_period_end: EXPIRES_MS / 1000
            }
        );

        let mut same_period = transaction(SIGNED_MS - 1);
        same_period.expires_date = Some(held * 1000);
        assert!(SIGNED_MS / 1000 < held, "the refunded period still runs");
        assert_eq!(
            decide(&same_period),
            RowMutation::None {
                reason: "stale_event"
            }
        );
        same_period.signed_date = SIGNED_MS + 1;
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
        let decide = |kind: &str, txn: &TransactionPayload| {
            fold(
                &NotificationEvent {
                    notification: &notification(kind, None),
                    transaction: Some(txn),
                },
                Some(&existing),
            )
        };
        let mut held = transaction(SIGNED_MS);
        held.expires_date = existing.current_period_end.map(|end| end * 1000);
        assert_eq!(decide("REFUND", &held), RowMutation::Deactivate);

        // And a revoked transaction deactivates under any type at all — even a
        // DID_RENEW that would otherwise have advanced the period.
        let mut revoked = transaction(SIGNED_MS);
        revoked.revocation_date = Some(SIGNED_MS);
        assert_eq!(
            decide("DID_RENEW", &revoked),
            RowMutation::DeactivateLater {
                current_period_end: EXPIRES_MS / 1000
            }
        );

        // One that names no period is read as the row's own.
        revoked.expires_date = None;
        assert_eq!(decide("REFUND", &revoked), RowMutation::Deactivate);
    }

    /// Apple retries for days, unordered: a stale EXPIRED must not undo what the
    /// row already knows about the same period.
    #[test]
    fn a_stale_event_is_ignored() {
        let existing = row(Some(SIGNED_MS));
        let expired = notification("EXPIRED", None);
        let decide = |row: &Subscription, signed_ms: i64| {
            let mut txn = transaction(signed_ms);
            txn.expires_date = existing.current_period_end.map(|end| end * 1000);
            fold(
                &NotificationEvent {
                    notification: &expired,
                    transaction: Some(&txn),
                },
                Some(row),
            )
        };
        let stale = RowMutation::None {
            reason: "stale_event",
        };
        assert_eq!(decide(&existing, SIGNED_MS - 1), stale);

        // Signed in the same millisecond, off wins over on, and a replay of it
        // then finds the row off.
        assert_eq!(decide(&existing, SIGNED_MS), RowMutation::Deactivate);
        let mut off = existing.clone();
        off.status = SubscriptionStatus::Inactive;
        assert_eq!(decide(&off, SIGNED_MS), stale);

        assert_eq!(decide(&existing, SIGNED_MS + 1), RowMutation::Deactivate);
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
            RowMutation::Revive.label(),
        ];
        assert_eq!(
            labels,
            ["ignored", "renewed", "deactivated", "touched", "revived"]
        );
    }

    /// A renewal is defined by the PERIOD it carries, so one that Apple delivers
    /// out of order still applies.
    ///
    /// The scenario: a `DID_CHANGE_RENEWAL_STATUS` at S2 overtakes the
    /// `DID_RENEW` at S1 it followed. The row then takes S1, its own word on the
    /// new period: keeping S2 would make a refund of that period signed between
    /// the two look stale.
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
                last_event_signed_date: SIGNED_MS - 5,
            }
        );
    }

    /// A `DID_RENEW` delivered AFTER the `REFUND` or `EXPIRED` it predates
    /// cannot switch that period on again. One for a LATER period does, however
    /// late: what switched the row off was about the period before.
    #[test]
    fn a_late_renewal_revives_a_row_only_for_a_later_period() {
        let mut off = row(Some(SIGNED_MS));
        off.status = SubscriptionStatus::Inactive;
        let n = notification("DID_RENEW", None);
        let mut late = transaction(SIGNED_MS - 5);
        let decide = |txn: &TransactionPayload| {
            fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(txn),
                },
                Some(&off),
            )
        };
        assert!(matches!(decide(&late), RowMutation::Renew { .. }));

        late.expires_date = off.current_period_end.map(|end| end * 1000);
        assert_eq!(
            decide(&late),
            RowMutation::None {
                reason: "stale_event"
            }
        );

        // Newer than what switched the row off, for the same period: Apple
        // reversed it.
        late.signed_date = SIGNED_MS + 1;
        assert_eq!(decide(&late), RowMutation::Revive);
    }

    /// A newer event for the period the row holds advances nothing: it must not
    /// reset the rebind budget. One for an earlier period does not count at all.
    #[test]
    fn a_newer_renewal_that_advances_nothing_only_touches() {
        let existing = row(Some(SIGNED_MS - 1));
        let held = existing.current_period_end.expect("period");
        for (end, expected) in [
            (held, RowMutation::Touch),
            (
                held - 1_000,
                RowMutation::None {
                    reason: "stale_event",
                },
            ),
        ] {
            let mut txn = transaction(SIGNED_MS);
            txn.expires_date = Some(end * 1000);
            let n = notification("DID_RENEW", None);
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &n,
                        transaction: Some(&txn),
                    },
                    Some(&existing),
                ),
                expected,
                "expires {end}"
            );
        }
    }

    /// No type is an exception: an older word on the period the row holds
    /// changes nothing, and one on a later period counts.
    #[test]
    fn an_older_event_counts_only_for_a_later_period() {
        let existing = row(Some(SIGNED_MS));
        let held = existing.current_period_end.map(|end| end * 1000);
        for (ty, revoked) in [
            ("DID_RENEW", false),
            ("EXPIRED", false),
            ("REFUND", true),
            ("DID_CHANGE_RENEWAL_STATUS", false),
            ("DID_RENEW", true),
        ] {
            let n = notification(ty, None);
            let mut txn = transaction(SIGNED_MS - 5);
            txn.revocation_date = revoked.then_some(SIGNED_MS - 5);
            let later = fold(
                &NotificationEvent {
                    notification: &n,
                    transaction: Some(&txn),
                },
                Some(&existing),
            );
            let label = if revoked || ty == "EXPIRED" {
                "deactivated"
            } else {
                "renewed"
            };
            assert_eq!(later.label(), label, "{ty}, revoked {revoked}");

            txn.expires_date = held;
            assert_eq!(
                fold(
                    &NotificationEvent {
                        notification: &n,
                        transaction: Some(&txn),
                    },
                    Some(&existing),
                ),
                RowMutation::None {
                    reason: "stale_event"
                },
                "{ty}, revoked {revoked}"
            );
        }
    }
}
