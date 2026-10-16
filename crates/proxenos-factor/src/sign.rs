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
//! 5. GET METADATA's 9c public key equals the enrolled one, generated on the
//!    token with PIN ALWAYS + touch ALWAYS (enroll's rules, re-read at every
//!    sign) — `key_invalidated`;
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

use proxenos_piv_card::readiness::{self, NotReady};

use crate::apdu;
use crate::card::{self, Card, CardError, Cards, Transmit};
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
    /// After `ready`, just before [`Desktop::ask_pin`]: the banner carrying
    /// the sheet line (P7-12). Never a refusal.
    fn banner(&mut self, sheet: &str);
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
    // Steps 2–6, on the card: `proxenos-piv-card`'s, shared with the Mac
    // helper's FFI (7.2b), so a token reads the same verdict on either.
    let card = readiness::open_ready(&mut cards, enrolled.serial, &enrolled.public_key)
        .map_err(not_ready)?;
    desktop.prompt_in_reach()?;
    Ok(card)
}

/// A readiness verdict as this helper's `factor_failure`.
fn not_ready(verdict: NotReady) -> Failure {
    match verdict {
        NotReady::Unavailable => Failure::SmartcardUnavailable,
        NotReady::Absent => Failure::TokenAbsent,
        NotReady::Busy => Failure::TokenBusy,
        NotReady::KeyInvalidated => Failure::KeyInvalidated,
        NotReady::PinBlocked => Failure::PinBlocked,
        NotReady::Unexpected => Failure::HelperUnavailable,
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
    desktop.banner(&sheet);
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
    if let Err(e) = readiness::select(tx) {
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

/// A card fault after `ready`. A busy card is `token_busy`, an unreachable
/// service `smartcard_unavailable`, a card that left the reader
/// `token_absent` — it names the fact (operator ruling 2026-10-14, gortyn/7.3;
/// 7.2a's reversible default read `helper_unavailable`), as the Mac's retry
/// read already does; a reset or any other fault is `helper_unavailable`.
/// All are spent: `ready` came first.
fn card_failure(e: CardError) -> Failure {
    match e {
        CardError::Busy => Failure::TokenBusy,
        CardError::Unavailable => Failure::SmartcardUnavailable,
        CardError::Removed => Failure::TokenAbsent,
        CardError::Reset | CardError::Malformed | CardError::Other => Failure::HelperUnavailable,
    }
}

#[cfg(test)]
#[path = "sign_tests.rs"]
mod tests;
