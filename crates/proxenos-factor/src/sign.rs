// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-factor sign <factor_file>` (gortyn/phase-7, P7-7): one ask.
//!
//! **Readiness, in THIS order, each to its string BEFORE `ready`** (nothing
//! is spent before it):
//! 1. pcscd reachable — `smartcard_unavailable`;
//! 2. the enrolled serial present — `token_absent` (a reader with another
//!    serial is never selected);
//! 3. not exclusively held — `token_busy`;
//! 4. the PIV applet selects — folded into 2: the serial is read INSIDE the
//!    PIV applet (GET SERIAL after SELECT), so a token whose applet does not
//!    select cannot be told to be the enrolled one and reads `token_absent`;
//!    a malformed answer from the chosen token is `helper_unavailable`;
//! 5. GET METADATA's 9c public key equals the enrolled one — `key_invalidated`;
//! 6. PIN retries > 0 — `pin_blocked`;
//! 7. a live graphical session the prompt can draw on (P7-13) —
//!    `session_locked` / `pin_required`;
//! 8. a prompt program resolves (P7-11) — `pin_required`.
//!
//! Then `ready`, the request and the sheet, ONE PIN entry and ONE VERIFY from
//! it (Q15): a wrong PIN ends the ask `pin_wrong` with no re-prompt; a
//! cancelled prompt is `declined`. The PIN is zeroized as soon as that VERIFY
//! is sent: a re-issued GENERAL AUTHENTICATE needs no fresh VERIFY (7.0, G2),
//! so nothing after it reads the PIN.
//!
//! **The sign loop** (Q1): GENERAL AUTHENTICATE over the request's SHA-256,
//! re-issued ONLY when it answers `6982` after waiting at least
//! [`TOUCH_WINDOW_FLOOR`] — the touch window expired with no touch. Each such
//! GA blocks for the whole window itself, so the loop never spins; it ends at
//! a signature, an error, or proxd's deadline (proxd kills the process). A
//! `6982` sooner than the floor is not a touch expiry and ends the ask. The
//! helper cannot see the deadline (the protocol carries none), so a GA killed
//! mid-window holds the card for the rest of it (≤ ~14.5 s, 7.0 G2: the next
//! connect blocked 11.5 s); the next ask waits for it before its own
//! `ready`, inside its own deadline, with nothing spent.

use std::io::{BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use p256::ecdsa::Signature;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::apdu;
use crate::card::{self, Card, CardError, Cards, OpenFailure, Transmit};
use crate::factor_file;
use crate::protocol::{self, Answer, Failure};

/// The shortest GENERAL AUTHENTICATE that can have been a touch-window
/// expiry: half the 14.46 s minimum window 7.0 measured (G2, N 20, 14.46–14.49
/// s on firmware 5.8.0; `docs/prds/gortyn/results/transcripts/
/// M7.0-g2-touch-window.txt`). A refusal the card makes at once comes back in
/// milliseconds (VERIFY 9.1 ms, GET METADATA 1.5 ms — G7), so the two cases
/// sit three orders of magnitude apart.
pub(crate) const TOUCH_WINDOW_FLOOR: Duration = Duration::from_secs(7);

/// What answers for the human: the live-session check, the prompt program,
/// and the PIN entry itself (P7-11, P7-13). Its second implementer is the
/// test rig's.
pub(crate) trait Desktop {
    /// Readiness steps 7 and 8, before `ready`: a session the prompt can draw
    /// on, and a prompt program. `Err` is the step's failure.
    fn prompt_in_reach(&mut self) -> Result<(), Failure>;
    /// After `ready`: ask for the PIN, the sheet line as the prompt text.
    fn ask_pin(&mut self, sheet: &str) -> PinEntry;
}

/// The prompt's outcome.
pub(crate) enum PinEntry {
    Entered(Zeroizing<Vec<u8>>),
    /// The human cancelled.
    Cancelled,
    /// No answer: the prompt failed, refused the text, or closed with no PIN.
    /// No VERIFY is ever sent for it.
    NoAnswer,
}

/// Run one ask, writing every protocol line to `out`. `establish` reaches the
/// smart-card service (step 1); `now` is the clock the sign loop measures the
/// touch window on.
pub(crate) fn run<C: Cards>(
    factor_file: &Path,
    establish: impl FnOnce() -> Result<C, CardError>,
    desktop: &mut impl Desktop,
    input: &mut impl BufRead,
    out: &mut impl Write,
    now: impl Fn() -> Instant,
) {
    protocol::say(out, protocol::VERSION_LINE);
    let mut card = match ready(factor_file, establish, desktop) {
        Ok(card) => card,
        Err(failure) => return protocol::say(out, &Answer::Failed(failure).line()),
    };
    protocol::say(out, "ready");
    let answer = answer(&mut card, desktop, input, now);
    protocol::say(out, &answer.line());
}

/// Steps 1–8, in order.
fn ready<C: Cards>(
    factor_file: &Path,
    establish: impl FnOnce() -> Result<C, CardError>,
    desktop: &mut impl Desktop,
) -> Result<C::Card, Failure> {
    let enrolled = factor_file::read(factor_file).ok_or(Failure::HelperUnavailable)?;
    let mut cards = establish().map_err(|_| Failure::SmartcardUnavailable)?;
    let mut card = card::open_pinned(&mut cards, enrolled.serial).map_err(|e| match e {
        OpenFailure::Unavailable => Failure::SmartcardUnavailable,
        OpenFailure::Absent => Failure::TokenAbsent,
        OpenFailure::Busy => Failure::TokenBusy,
    })?;

    // Steps 5 and 6 re-select PIV first (the card is shared: another client
    // may have selected another applet since the serial was read), as plain
    // commands with one bounded retry (card.rs's module doc: a transaction
    // would wait behind another client's exactly as these commands do).
    key_and_pin(&mut card, &enrolled.public_key)?;

    desktop.prompt_in_reach()?;
    Ok(card)
}

/// Steps 5 and 6: GET METADATA's 9c key is the enrolled one, and the PIN has
/// retries left.
fn key_and_pin(tx: &mut dyn Transmit, enrolled: &[u8; apdu::SEC1_P256_LEN]) -> Result<(), Failure> {
    // No transaction (card.rs's module doc), so another client's applet
    // switch can land between these commands, and whatever applet it left
    // selected answers in PIV's place — an empty slot's `6a88` included. So
    // every verdict an ANSWER gives (`key_invalidated`, `pin_blocked`, or an
    // answer PIV would not give) is confirmed by one more pass from a fresh
    // SELECT; a card fault is not retried (#643's review pre-check and its
    // delta review).
    match key_and_pin_once(tx, enrolled) {
        Err(Attempt::Answered(_)) => key_and_pin_once(tx, enrolled).map_err(Attempt::failure),
        done => done.map_err(Attempt::failure),
    }
}

/// How one pass of steps 5–6 failed.
enum Attempt {
    /// The token's answers gave this verdict: worth one more pass.
    Answered(Failure),
    /// A card fault.
    Faulted(Failure),
}

impl Attempt {
    fn failure(self) -> Failure {
        match self {
            Self::Answered(failure) | Self::Faulted(failure) => failure,
        }
    }

    /// An exchange that failed. A response this module will not read (no
    /// status word, an over-long chain) is an answer PIV would not give,
    /// like an unexpected status word: retried, whichever command drew it.
    fn from_card(e: CardError) -> Self {
        match e {
            CardError::Malformed => Self::Answered(Failure::HelperUnavailable),
            e => Self::Faulted(card_failure_before_ready(e)),
        }
    }
}

fn key_and_pin_once(
    tx: &mut dyn Transmit,
    enrolled: &[u8; apdu::SEC1_P256_LEN],
) -> Result<(), Attempt> {
    let unexpected = Attempt::Answered(Failure::HelperUnavailable);
    select(tx).map_err(Attempt::from_card)?;
    let key = card::exchange(tx, &apdu::get_metadata(apdu::SLOT_9C)).map_err(Attempt::from_card)?;
    match key.sw {
        apdu::SW_OK => {}
        // An empty slot: the enrolled key is gone.
        apdu::SW_NOT_FOUND => return Err(Attempt::Answered(Failure::KeyInvalidated)),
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
                Attempt::Answered(Failure::KeyInvalidated)
            }
            _ => unexpected,
        });
    };
    if key.public_key != *enrolled {
        return Err(Attempt::Answered(Failure::KeyInvalidated));
    }

    match pin_retries(tx).map_err(Attempt::from_card)? {
        None => Err(Attempt::Answered(Failure::HelperUnavailable)),
        Some(0) => Err(Attempt::Answered(Failure::PinBlocked)),
        Some(_) => Ok(()),
    }
}

/// Step 6's read, shared with `enroll`'s check before its prompt (#647's
/// delta review, D9): the PIN's retries left, from GET METADATA on the PIN
/// slot, or `None` for an answer that is not a PIN counter. Each caller maps
/// it to its own error.
pub(crate) fn pin_retries(tx: &mut dyn Transmit) -> Result<Option<u8>, CardError> {
    let pin = card::exchange(tx, &apdu::get_metadata(apdu::SLOT_PIN))?;
    Ok(pin
        .ok()
        .then(|| apdu::parse_pin_retries(&pin.data))
        .flatten()
        .map(|(_, remaining)| remaining))
}

/// SELECT PIV at the head of a phase. A token whose PIV applet no longer
/// selects is a malformed answer (`helper_unavailable`).
fn select(tx: &mut dyn Transmit) -> Result<(), CardError> {
    let selected = card::exchange(tx, &apdu::select())?;
    if selected.ok() {
        Ok(())
    } else {
        Err(CardError::Malformed)
    }
}

/// After `ready`: the request, the PIN, the VERIFY, the sign loop.
fn answer(
    card: &mut impl Card,
    desktop: &mut impl Desktop,
    input: &mut impl BufRead,
    now: impl Fn() -> Instant,
) -> Answer {
    let Some((request, sheet)) = protocol::read_request(input) else {
        return Answer::Failed(Failure::HelperUnavailable);
    };
    let pin = match desktop.ask_pin(&sheet) {
        PinEntry::Entered(pin) => pin,
        PinEntry::Cancelled => return Answer::Declined,
        PinEntry::NoAnswer => return Answer::Failed(Failure::HelperUnavailable),
    };
    // A PIN no token accepts is never sent: wrong, with no retry burned.
    let Some(verify) = apdu::verify(&pin) else {
        return Answer::Failed(Failure::PinWrong);
    };
    drop(pin);
    let digest: [u8; 32] = Sha256::digest(&request).into();
    // No `Touch`: proxd's deadline ends this ask, so `Untouched` never
    // comes back. The VERIFY is held until a transaction begins (a reset
    // during the prompt is reconnected once): ONE VERIFY, sent at most once,
    // zeroized either way.
    let mut verify = Some(verify);
    let signed = card::transaction_after_prompt(card, |tx| {
        let verify = verify.take().expect("the transaction runs once");
        sign(tx, verify, &digest, &now, None)
    });
    match signed {
        Ok(Ok(answer)) => answer,
        Ok(Err(Untouched)) => Answer::Failed(Failure::HelperUnavailable),
        Err(e) => Answer::Failed(card_failure(e)),
    }
}

/// No touch before the caller's own deadline (`enroll`'s; proxd's asks have
/// none here — proxd kills the helper at its deadline).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Untouched;

/// A caller that tells the human to touch, and bounds the wait itself
/// (`enroll`). `prompt` runs once, after the VERIFY succeeded and before the
/// first GA — never for a wrong PIN — and the `within` budget starts there,
/// so time spent waiting on the card is not taken from it (#647's delta
/// review, D3 and D4).
pub(crate) struct Touch<'a> {
    pub(crate) within: Duration,
    pub(crate) prompt: &'a mut dyn FnMut(),
}

/// VERIFY once, then GENERAL AUTHENTICATE until a signature or an end. The
/// VERIFY APDU — the PIN's last copy — is dropped (zeroized) before the first
/// GA. `enroll`'s proving signature runs it too, with a [`Touch`]: a touch
/// window that expires at or after its budget is not re-issued —
/// [`Untouched`].
pub(crate) fn sign(
    tx: &mut dyn Transmit,
    verify: Zeroizing<Vec<u8>>,
    digest: &[u8; 32],
    now: &impl Fn() -> Instant,
    touch: Option<Touch<'_>>,
) -> Result<Answer, Untouched> {
    let failed = |failure| Ok(Answer::Failed(failure));
    // Re-select PIV: the card was shared while the PIN was asked for, and
    // the VERIFY must reach the PIV applet, not whatever another client left
    // selected.
    if let Err(e) = select(tx) {
        return failed(card_failure(e));
    }
    let verified = card::exchange(tx, &verify);
    drop(verify);
    match verified {
        Ok(r) if r.ok() => {}
        Ok(r) if r.sw & 0xfff0 == 0x63c0 => return failed(Failure::PinWrong),
        Ok(r) if r.sw == apdu::SW_PIN_BLOCKED => return failed(Failure::PinBlocked),
        Ok(_) => return failed(Failure::HelperUnavailable),
        Err(e) => return failed(card_failure(e)),
    }
    let touch_by = touch.map(|touch| {
        (touch.prompt)();
        now() + touch.within
    });
    let command = apdu::general_authenticate(digest);
    loop {
        let started = now();
        let response = match card::exchange(tx, &command) {
            Ok(r) => r,
            Err(e) => return failed(card_failure(e)),
        };
        match response.sw {
            apdu::SW_OK => {
                return Ok(apdu::parse_signature(&response.data)
                    .and_then(low_s)
                    .map_or(Answer::Failed(Failure::HelperUnavailable), Answer::Signed));
            }
            apdu::SW_SECURITY_STATUS
                if now().saturating_duration_since(started) >= TOUCH_WINDOW_FLOOR =>
            {
                if touch_by.is_some_and(|by| now() >= by) {
                    return Err(Untouched);
                }
            }
            apdu::SW_PIN_BLOCKED => return failed(Failure::PinBlocked),
            _ => return failed(Failure::HelperUnavailable),
        }
    }
}

/// DER → raw r‖s with S normalized low (decision 1: the token emits high-S
/// about half the time, 7.0 G8; the helper normalizes regardless).
pub(crate) fn low_s(der: &[u8]) -> Option<[u8; 64]> {
    let signature = Signature::from_der(der).ok()?;
    let signature = signature.normalize_s().unwrap_or(signature);
    Some(signature.to_bytes().into())
}

/// A card fault between opening the card and `ready`: as after it, except a
/// card that LEFT the reader is simply absent — `token_absent`, the step-2
/// string, nothing spent — and a card RESET under us is another client acting
/// on it — `token_busy`, as the same reset reads during identification
/// (`card::open_pinned`; #643's delta review). Not retried: pcsc-lite keeps
/// answering a reset handle `SCARD_W_RESET_CARD` until it reconnects.
fn card_failure_before_ready(e: CardError) -> Failure {
    match e {
        CardError::Removed => Failure::TokenAbsent,
        CardError::Reset => Failure::TokenBusy,
        e => card_failure(e),
    }
}

/// A card fault after `ready`. A busy card is `token_busy`, an unreachable
/// service `smartcard_unavailable`; a card that left or was reset, or any
/// other fault, is `helper_unavailable` (the default the arbiter ruled reversible: a removed
/// card after `ready` could also read `token_absent` — an operator check).
fn card_failure(e: CardError) -> Failure {
    match e {
        CardError::Busy => Failure::TokenBusy,
        CardError::Unavailable => Failure::SmartcardUnavailable,
        CardError::Removed | CardError::Reset | CardError::Malformed | CardError::Other => {
            Failure::HelperUnavailable
        }
    }
}

#[cfg(test)]
#[path = "sign_tests.rs"]
mod tests;
