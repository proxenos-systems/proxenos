// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! Which of Apple's words about a subscription counts, whatever order they
//! arrive in.
//!
//! Apple does not order its notices and retries them for days, and a phone can
//! present a copy of any purchase it has. So a row holds the newest word on its
//! LATEST purchase, and [`next`] compares in that order: first the purchase,
//! then, for the same purchase, the time Apple signed the word. A word about an
//! older purchase changes nothing, however lately it was signed.
//!
//! The row's signing time is therefore a time about the purchase it holds, and
//! it can go DOWN when a later purchase takes over. One time for all purchases
//! is what this replaces: a word about an old purchase made a true word about
//! the new one look stale, which left refunded rows on and paid rows off.
//!
//! A purchase is told by its period's end. That is Apple's `expiresDate`, which
//! every renewal moves forward.
//!
//! Where a row does not end on the newest word about its latest purchase:
//!
//! - A purchase made later that ENDS sooner counts as an older one. Another
//!   mesh cannot claim the row with it either, until a purchase that ends later.
//! - A renewal-status notice signed after a reversed refund switches the row on
//!   if it arrives before the refund, and not if it arrives after. On a row
//!   that is off it still moves the signing time, so the reversed purchase's
//!   copy counts only if Apple signed that copy after the notice.
//! - A copy from ANOTHER mesh is refused if it changes nothing here, so one of an
//!   earlier purchase never moves a row; if it names no later purchase and the
//!   row is off; or if the row has no moves left
//!   ([`crate::store::MAX_REBINDS_PER_PERIOD`]). A mesh set up just after a
//!   renewal is refused until its phone has fetched that renewal.
//! - Some words never get here: a notice for a purchase no row holds, a word
//!   whose app, product or environment this deployment does not admit, a
//!   purchase notice or a phone's copy without a period, an unrevoked notice of
//!   a type [`crate::appstore::fold`] does not handle (`REFUND_REVERSED` is
//!   one), and a revoked copy that a phone presents.
//! - A row written before this rule may hold a time from another purchase.
//!
//! Which mesh holds the row is the bind's own decision, not this rule's
//! ([`crate::store::SqliteSubscriptionRepo::bind_app_store_transaction`]).

/// What the rule reads of a row, and what it says the row holds next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The held purchase's period end, unix SECONDS; `None` never expires.
    pub end: Option<i64>,
    /// When Apple signed the newest word on THAT purchase, in MILLISECONDS.
    pub signed_ms: Option<i64>,
    /// Whether the row entitles, as far as Apple's word goes.
    pub active: bool,
    /// How often the held purchase has moved between mesh roots.
    pub rebinds: i64,
}

/// What a word says about the purchase it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// Bought, renewed, or presented by a phone and not revoked.
    On,
    /// Expired, refunded or revoked.
    Off,
    /// Auto-renew was switched. It says nothing about the purchase itself, but
    /// it names the subscription's latest one.
    RenewalStatus,
}

/// One verified word from Apple.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    /// What it says.
    pub says: Says,
    /// The named purchase's period end, unix SECONDS. A word without one is
    /// read as being about the purchase the row holds.
    pub end: Option<i64>,
    /// When Apple signed it, in MILLISECONDS.
    pub signed_ms: i64,
}

/// Where a word stands against what the row holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// About a later purchase; its signing time does not matter.
    Later,
    /// About the held purchase, and newer than the row's word on it.
    Newer,
    /// About the held purchase, and not newer: a replay or a late delivery.
    Stale,
    /// About an earlier purchase.
    Earlier,
}

/// Place `word` against `row`.
///
/// Two words on one purchase signed in the same millisecond: the one that
/// switches the row off wins, whichever arrives first.
pub fn place(row: &Held, word: &Word) -> Place {
    match (word.end, row.end) {
        (Some(_), None) => return Place::Later,
        (Some(named), Some(held)) if named > held => return Place::Later,
        (Some(named), Some(held)) if named < held => return Place::Earlier,
        _ => {}
    }
    let newer = row.signed_ms.is_none_or(|held| {
        word.signed_ms > held || (word.signed_ms == held && word.says == Says::Off && row.active)
    });
    if newer { Place::Newer } else { Place::Stale }
}

/// What the row holds after `word`, or `None` when the word changes nothing.
///
/// The ONE rule, for both writers: the notification fold and the bind. Each
/// calls it inside the `BEGIN IMMEDIATE` transaction that read the row, so
/// `row` is still what the store holds when the answer is written.
///
/// The rebind count belongs to the purchase: a later one starts at zero, except
/// that one brought by another mesh is itself a move, which the bind counts on
/// from the old number. A refund or an expiry of a later purchase starts it too,
/// and gives nothing away, because a row that is off cannot be moved.
pub fn next(row: &Held, word: &Word) -> Option<Held> {
    let active = match (place(row, word), word.says) {
        (Place::Stale | Place::Earlier, _) => return None,
        (_, Says::On) => true,
        (_, Says::Off) => false,
        // Auto-renew alone never switches a row on. A later purchase it names
        // does, if that was still running when Apple signed the word: the
        // subscriber paid again, and the purchase notice is still on its way
        // (t13/76). Apple's own time decides, never a host clock.
        (Place::Later, Says::RenewalStatus) if !row.active && !word.names_a_running_period() => {
            return None;
        }
        (Place::Later, Says::RenewalStatus) => true,
        (Place::Newer, Says::RenewalStatus) => row.active,
    };
    let later = place(row, word) == Place::Later;
    Some(Held {
        end: word.end.or(row.end),
        signed_ms: Some(word.signed_ms),
        active,
        rebinds: if later { 0 } else { row.rebinds },
    })
}

impl Word {
    /// Whether the named period had not ended when Apple signed the word. The
    /// end is exclusive, as everywhere.
    fn names_a_running_period(&self) -> bool {
        self.end
            .is_some_and(|end| self.signed_ms.div_euclid(1000) < end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three purchases' period ends, unix seconds.
    const FIRST: i64 = 1_000;
    const SECOND: i64 = 2_000;
    const THIRD: i64 = 3_000;

    /// A row on the first purchase, as the first bind leaves it.
    const BOUND: Held = Held {
        end: Some(FIRST),
        signed_ms: Some(0),
        active: true,
        rebinds: 2,
    };

    fn word(says: Says, end: i64, signed_ms: i64) -> Word {
        Word {
            says,
            end: Some(end),
            signed_ms,
        }
    }

    /// Every word about one subscription, STRONGEST FIRST: the first of them
    /// that Apple has signed decides what the row holds. Written by hand, not
    /// derived from [`next`].
    fn words_by_strength() -> Vec<(&'static str, Word)> {
        use Says::{Off, On, RenewalStatus};
        vec![
            ("refund of the third", word(Off, THIRD, 90)),
            ("the third bought", word(On, THIRD, 80)),
            ("the second, refund reversed", word(On, SECOND, 40)),
            ("refund of the second", word(Off, SECOND, 30)),
            // Signed in the refund's own millisecond: off wins.
            ("the second's copy, same instant", word(On, SECOND, 30)),
            ("auto-renew off", word(RenewalStatus, SECOND, 20)),
            ("the second renewed", word(On, SECOND, 10)),
            // About the first purchase, all of them signed late.
            ("late refund of the first", word(Off, FIRST, 95)),
            ("the first's copy", word(On, FIRST, 50)),
            ("the first expired", word(Off, FIRST, 45)),
        ]
    }

    /// Call `visit` with every order of `left`, each prefix included.
    fn each_order(row: Held, left: &mut Vec<Word>, done: usize, visit: &mut impl FnMut(Held)) {
        if done == left.len() {
            visit(row);
            return;
        }
        for i in done..left.len() {
            left.swap(done, i);
            let after = next(&row, &left[done]).unwrap_or(row);
            // The same word delivered twice changes nothing.
            assert_eq!(next(&after, &left[done]), None, "{:?}", left[done]);
            each_order(after, left, done + 1, visit);
            left.swap(done, i);
        }
    }

    /// The whole point: for EVERY set of up to six of these words, and every
    /// order of each, one with a word delivered twice included, the row ends on
    /// what the strongest of them says.
    #[test]
    fn the_order_of_arrival_decides_nothing() {
        let words = words_by_strength();
        let mut orders = 0u32;
        for set in 1u32..(1 << words.len()) {
            if set.count_ones() > 6 {
                continue;
            }
            let chosen: Vec<&(&str, Word)> = words
                .iter()
                .enumerate()
                .filter(|(i, _)| set & (1 << i) != 0)
                .map(|(_, word)| word)
                .collect();
            let strongest = chosen[0].1;
            let expected = (strongest.end, strongest.says != Says::Off);
            let names: Vec<&str> = chosen.iter().map(|(name, _)| *name).collect();

            let mut left: Vec<Word> = chosen.iter().map(|(_, word)| *word).collect();
            if left.len() < 6 {
                // The weakest word again: a retry that arrives last or first.
                left.push(left[left.len() - 1]);
            }
            each_order(BOUND, &mut left, 0, &mut |row| {
                orders += 1;
                assert_eq!((row.end, row.active), expected, "{names:?}");
            });
        }
        assert!(
            orders > 100_000,
            "the test would be vacuous: {orders} orders"
        );
    }

    /// The rebind count belongs to the purchase.
    #[test]
    fn only_a_later_purchase_starts_the_rebind_count_again() {
        for (word, rebinds) in [
            (word(Says::On, SECOND, 1), 0),
            (word(Says::Off, SECOND, 1), 0),
            (word(Says::RenewalStatus, SECOND, 1), 0),
            (word(Says::On, FIRST, 1), 2),
            (word(Says::Off, FIRST, 1), 2),
            (word(Says::RenewalStatus, FIRST, 1), 2),
        ] {
            let after = next(&BOUND, &word).expect("newer");
            assert_eq!(after.rebinds, rebinds, "{word:?}");
            assert_eq!(after.signed_ms, Some(1), "{word:?}");
        }
    }

    /// A word without a period is about the purchase the row holds, and a row
    /// without one, or without a signing time, takes the next word that has it.
    #[test]
    fn a_missing_period_or_time_is_decided_too() {
        let ended = Word {
            end: None,
            ..word(Says::Off, FIRST, 1)
        };
        let off = next(&BOUND, &ended).expect("newer");
        assert_eq!((off.end, off.active), (Some(FIRST), false));
        assert_eq!(
            place(
                &BOUND,
                &Word {
                    signed_ms: 0,
                    says: Says::On,
                    ..ended
                }
            ),
            Place::Stale
        );

        let open_ended = Held { end: None, ..BOUND };
        assert_eq!(place(&open_ended, &word(Says::On, FIRST, -1)), Place::Later);
        let unstamped = Held {
            signed_ms: None,
            ..BOUND
        };
        assert_eq!(place(&unstamped, &word(Says::On, FIRST, -1)), Place::Newer);
    }

    /// Limits, stated so that a change to one is seen.
    #[test]
    fn known_limits() {
        // A purchase made later that ends sooner counts as an older one.
        let refunded = next(&BOUND, &word(Says::Off, SECOND, 30)).expect("later");
        assert_eq!(next(&refunded, &word(Says::On, SECOND - 1, 60)), None);

        // Auto-renew switched after a reversed refund: first, it switches the
        // row on for the purchase it names, and the refund is then stale; second,
        // it may not switch that purchase on again.
        let (refund, status) = (
            word(Says::Off, SECOND, 30),
            word(Says::RenewalStatus, SECOND, 50),
        );
        let first = next(&BOUND, &status).expect("later");
        assert!(first.active && next(&first, &refund).is_none());
        let second = next(&refunded, &status).expect("newer");
        assert!(!second.active);
        // The time has moved: the reversal's copy, signed before the notice, is
        // stale now.
        assert_eq!(next(&second, &word(Says::On, SECOND, 40)), None);
    }
}
