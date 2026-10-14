// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The lines the helper writes, and the two it reads: `proxenos-approval/1`,
//! the runner's protocol (`proxenos-daemon/src/approval/runner.rs`, its module
//! doc), unchanged for this helper (decision 14, Q5):
//!
//! ```text
//! helper → proxenos-approval/1
//! helper → ready | failed <kind>        nothing is spent before `ready`
//! proxd  → <request, lowercase hex>
//! proxd  → <sheet text, one UTF-8 line>
//! helper → ok <128 lowercase hex> | declined | failed <kind>
//! ```
//!
//! The `failed` kinds are the registered `factor_failure` strings
//! (`proxenos_grants::approval::FactorFailure::as_str`, append-only); the
//! helper names only those it may report, and the runner treats any other
//! token as `helper_unavailable`. Nothing goes to stderr — proxd discards it.

use std::io::{BufRead, Write};

/// The version line: it names the protocol, not the binary (Q5).
pub(crate) const VERSION_LINE: &str = "proxenos-approval/1";

/// The longest request line read, in hex characters: the request is a few
/// hundred bytes (`ApprovalRequest`), so this is slack, not a fit.
pub(crate) const MAX_REQUEST_HEX: usize = 8 * 1024;

/// The longest sheet line read, in bytes — the runner's framing cap
/// (`MAX_SHEET_TEXT_BYTES`).
pub(crate) const MAX_SHEET_BYTES: usize = 2048;

/// A `failed <kind>` the helper reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    #[cfg_attr(
        all(target_os = "linux", not(test)),
        expect(dead_code, reason = "P7-13's, the milestone's second sub-PR")
    )]
    SessionLocked,
    KeyInvalidated,
    HelperUnavailable,
    TokenAbsent,
    TokenBusy,
    SmartcardUnavailable,
    PinRequired,
    PinWrong,
    PinBlocked,
}

impl Failure {
    /// The registered string — exact, as the runner matches it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::SessionLocked => "session_locked",
            Self::KeyInvalidated => "key_invalidated",
            Self::HelperUnavailable => "helper_unavailable",
            Self::TokenAbsent => "token_absent",
            Self::TokenBusy => "token_busy",
            Self::SmartcardUnavailable => "smartcard_unavailable",
            Self::PinRequired => "pin_required",
            Self::PinWrong => "pin_wrong",
            Self::PinBlocked => "pin_blocked",
        }
    }
}

/// The helper's one answer after `ready`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// P-256 r‖s, S normalized low.
    Signed([u8; 64]),
    /// The human cancelled the PIN prompt.
    Declined,
    Failed(Failure),
}

impl Answer {
    pub(crate) fn line(&self) -> String {
        match self {
            Self::Signed(rs) => format!("ok {}", hex(rs)),
            Self::Declined => "declined".to_owned(),
            Self::Failed(failure) => format!("failed {}", failure.as_str()),
        }
    }
}

/// Write one protocol line. A write error is ignored: proxd has gone, and
/// with it anyone to tell.
pub(crate) fn say(out: &mut impl Write, line: &str) {
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// The request and the sheet text proxd sends after `ready`, or `None` for
/// anything else: a missing line, an over-long one, non-lowercase-hex
/// request, an empty sheet or one carrying a control character.
pub(crate) fn read_request(input: &mut impl BufRead) -> Option<(Vec<u8>, String)> {
    let request = read_line(input, MAX_REQUEST_HEX)?;
    let request = unhex(&request)?;
    let sheet = read_line(input, MAX_SHEET_BYTES)?;
    if request.is_empty() || sheet.is_empty() || sheet.chars().any(char::is_control) {
        return None;
    }
    Some((request, sheet))
}

/// One complete UTF-8 line of at most `max` bytes, newline excluded, read
/// without buffering more than `max + 1` bytes of it.
fn read_line(input: &mut impl BufRead, max: usize) -> Option<String> {
    let mut line = Vec::new();
    loop {
        let buf = input.fill_buf().ok()?;
        if buf.is_empty() {
            return None;
        }
        let (chunk, used, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (&buf[..i], i + 1, true),
            None => (buf, buf.len(), false),
        };
        if line.len() + chunk.len() > max {
            return None;
        }
        line.extend_from_slice(chunk);
        input.consume(used);
        if done {
            return String::from_utf8(line).ok();
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 0xf)]));
    }
    s
}

/// Lowercase hex only (the runner encodes lowercase; anything else is not
/// the protocol).
pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let (pairs, []) = bytes.as_chunks::<2>() else {
        return None;
    };
    pairs
        .iter()
        .map(|[hi, lo]| Some(digit(*hi)? << 4 | digit(*lo)?))
        .collect()
}
