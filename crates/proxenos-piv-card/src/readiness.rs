// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A sign's readiness on the card, BEFORE `ready` (nothing is spent before
//! it): the enrolled serial present, not held, its 9c key the enrolled one
//! (generated on the token, PIN ALWAYS + touch ALWAYS — enroll's rules),
//! its PIN with retries left — `proxenos-factor`'s sign steps 2–6 (its
//! module doc numbers them). The Linux helper and the Mac helper's FFI (7.2b)
//! both run THIS function, so a token reads the same verdict on either; each
//! maps a [`NotReady`] to its own `factor_failure` string.
//!
//! **No transaction** (`crate::card`'s module doc): the Mac reads are
//! transaction-free by ruling, and on Linux a transaction would wait behind
//! another client's exactly as these commands do. So another client's applet
//! switch can land between two commands, and a verdict an ANSWER gives is
//! confirmed by one more pass from a fresh SELECT.

use proxenos_piv_attestation::{PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS};

use crate::apdu;
use crate::card::{self, CardError, Cards, OpenFailure, Transmit};

/// Why the enrolled token is not ready to sign. Each is one `factor_failure`
/// string, named on its variant; the callers map them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotReady {
    /// `smartcard_unavailable`: the smart-card service dropped away.
    Unavailable,
    /// `token_absent`: no reader answered the enrolled serial, or the card
    /// left the reader.
    Absent,
    /// `token_busy`: held by another client, or reset under us.
    Busy,
    /// `key_invalidated`: slot 9c no longer holds the enrolled key, or holds
    /// it without enroll's rules (generated on the token, PIN ALWAYS + touch
    /// ALWAYS).
    KeyInvalidated,
    /// `pin_blocked`.
    PinBlocked,
    /// `helper_unavailable`: an answer PIV would not give, or a card fault.
    Unexpected,
}

/// The reader holding `serial`, connected SHARED with PIV selected, once its
/// 9c key is `enrolled` and its PIN has retries left. Establishing the
/// service (step 1) is the caller's.
pub fn open_ready<C: Cards>(
    cards: &mut C,
    serial: u32,
    enrolled: &[u8; apdu::SEC1_P256_LEN],
) -> Result<C::Card, NotReady> {
    let mut card = card::open_pinned(cards, serial).map_err(|e| match e {
        OpenFailure::Unavailable => NotReady::Unavailable,
        OpenFailure::Absent => NotReady::Absent,
        OpenFailure::Busy => NotReady::Busy,
    })?;
    // Re-select PIV first (the card is shared: another client may have
    // selected another applet since the serial was read), as plain commands
    // with one bounded retry.
    key_and_pin(&mut card, enrolled)?;
    Ok(card)
}

/// Steps 5 and 6: GET METADATA's 9c key is the enrolled one, generated on
/// the token with PIN ALWAYS + touch ALWAYS, and the PIN has retries left.
fn key_and_pin(
    tx: &mut dyn Transmit,
    enrolled: &[u8; apdu::SEC1_P256_LEN],
) -> Result<(), NotReady> {
    // Whatever applet another client left selected answers in PIV's place —
    // an empty slot's `6a88` included. So every verdict an ANSWER gives
    // (`key_invalidated`, `pin_blocked`, or an answer PIV would not give) is
    // confirmed by one more pass from a fresh SELECT; a card fault is not
    // retried (#643's review pre-check and its delta review).
    match key_and_pin_once(tx, enrolled) {
        Err(Attempt::Answered(_)) => key_and_pin_once(tx, enrolled).map_err(Attempt::verdict),
        done => done.map_err(Attempt::verdict),
    }
}

/// How one pass of steps 5–6 failed.
enum Attempt {
    /// The token's answers gave this verdict: worth one more pass.
    Answered(NotReady),
    /// A card fault.
    Faulted(NotReady),
}

impl Attempt {
    fn verdict(self) -> NotReady {
        match self {
            Self::Answered(verdict) | Self::Faulted(verdict) => verdict,
        }
    }

    /// An exchange that failed. A response this crate will not read (no
    /// status word, an over-long chain) is an answer PIV would not give,
    /// like an unexpected status word: retried, whichever command drew it.
    fn from_card(e: CardError) -> Self {
        match e {
            CardError::Malformed => Self::Answered(NotReady::Unexpected),
            e => Self::Faulted(fault(e)),
        }
    }
}

fn key_and_pin_once(
    tx: &mut dyn Transmit,
    enrolled: &[u8; apdu::SEC1_P256_LEN],
) -> Result<(), Attempt> {
    let unexpected = Attempt::Answered(NotReady::Unexpected);
    select(tx).map_err(Attempt::from_card)?;
    let key = card::exchange(tx, &apdu::get_metadata(apdu::SLOT_9C)).map_err(Attempt::from_card)?;
    match key.sw {
        apdu::SW_OK => {}
        // An empty slot: the enrolled key is gone.
        apdu::SW_NOT_FOUND => return Err(Attempt::Answered(NotReady::KeyInvalidated)),
        // Anything else (an instruction the token does not know, another
        // applet's answer) says nothing about the key.
        _ => return Err(unexpected),
    }
    let Some(key) = apdu::parse_key_metadata(&key.data) else {
        // A key of another algorithm now holds 9c (GET METADATA answered,
        // with no P-256 point): the enrolled key is gone (#644's delta
        // review). Anything unreadable says nothing about the key.
        return Err(match apdu::metadata_algorithm(&key.data) {
            Some(algorithm) if algorithm != apdu::ALG_ECCP256 => {
                Attempt::Answered(NotReady::KeyInvalidated)
            }
            _ => unexpected,
        });
    };
    // Enroll's key rules, re-read on every sign (gortyn/7 secreview S2): the
    // daemon verifies no attestation signature (decision 18), so a factor
    // file its uid wrote by hand can name an IMPORTED 9c key, or one whose
    // touch policy is NEVER, behind a leaf that claims ALWAYS/ALWAYS. This
    // reads the token's own answer, not the file's leaf.
    if key.public_key != *enrolled
        || key.origin != apdu::ORIGIN_GENERATED
        || (key.pin_policy, key.touch_policy) != (PIN_POLICY_ALWAYS, TOUCH_POLICY_ALWAYS)
    {
        return Err(Attempt::Answered(NotReady::KeyInvalidated));
    }

    match pin_retries(tx).map_err(Attempt::from_card)? {
        None => Err(Attempt::Answered(NotReady::Unexpected)),
        Some(0) => Err(Attempt::Answered(NotReady::PinBlocked)),
        Some(_) => Ok(()),
    }
}

/// Step 6's read, shared with `enroll`'s check before its prompt (#647's
/// delta review, D9) and the Mac's read after CryptoTokenKit's −5 (#644's
/// review, F2): the PIN's retries left, from GET METADATA on the PIN slot,
/// or `None` for an answer that is not a PIN counter. Each caller maps it to
/// its own error.
pub fn pin_retries(tx: &mut dyn Transmit) -> Result<Option<u8>, CardError> {
    let pin = card::exchange(tx, &apdu::get_metadata(apdu::SLOT_PIN))?;
    Ok(pin
        .ok()
        .then(|| apdu::parse_pin_retries(&pin.data))
        .flatten()
        .map(|(_, remaining)| remaining))
}

/// SELECT PIV at the head of a phase. A token whose PIV applet no longer
/// selects is a malformed answer.
pub fn select(tx: &mut dyn Transmit) -> Result<(), CardError> {
    let selected = card::exchange(tx, &apdu::select())?;
    if selected.ok() {
        Ok(())
    } else {
        Err(CardError::Malformed)
    }
}

/// A card fault between opening the card and `ready`. A card that LEFT the
/// reader is simply absent — the step-2 verdict, nothing spent — and a card
/// RESET under us is another client acting on it, as the same reset reads
/// during identification (`card::open_pinned`; #643's delta review). Not
/// retried: pcsc-lite keeps answering a reset handle `SCARD_W_RESET_CARD`
/// until it reconnects.
pub fn fault(e: CardError) -> NotReady {
    match e {
        CardError::Removed => NotReady::Absent,
        CardError::Reset | CardError::Busy => NotReady::Busy,
        CardError::Unavailable => NotReady::Unavailable,
        CardError::Malformed | CardError::Other => NotReady::Unexpected,
    }
}

#[cfg(test)]
#[path = "readiness_tests.rs"]
mod tests;
