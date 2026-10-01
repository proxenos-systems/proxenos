// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Host-side filter for `sandbox attach` output.
//!
//! The bytes a sandbox prints reach the operator's NATIVE terminal emulator,
//! and the program printing them is, by design, an untrusted agent. Some
//! escape sequences make a terminal act on the host rather than draw text:
//! write the clipboard (an agent could plant a command for the operator to
//! paste into a host shell), receive a file, raise a desktop notification
//! that looks like the host's own. The app's xterm.js pane loads no addon for
//! any of these; this filter gives the CLI the same footing by dropping them
//! before they are written. Everything else that is well-formed UTF-8 passes
//! byte-for-byte; malformed UTF-8 is dropped (below).
//!
//! The safety argument, which the shape of the state machine follows:
//! - **Every ESC is examined from ground level.** A terminal's DEC-style parser
//!   ends any OSC/DCS/SOS/PM/APC string at ESC (`ESC \` is ST) and starts a new
//!   escape there, so this filter does the same. Consequently a string we let
//!   through needs no tracking at all: its body is non-ESC bytes, which cannot
//!   introduce a sequence, and its first ESC is judged afresh. (This is also why
//!   tmux's `ESC ESC` doubling is NOT treated as an escaped ESC: the terminal
//!   would end the DCS there and run what follows.)
//! - **No C1 control reaches the terminal, in any encoding, and the output is
//!   always well-formed UTF-8.** A terminal may act on a C1 code point (U+009D
//!   OSC, U+0090 DCS, U+009C ST) whether it arrives as a raw 8-bit byte or
//!   UTF-8-encoded (`C2 9D` — VTE decodes first, then parses). So every byte
//!   at or above 0x80 goes through a STRICT UTF-8 decoder before the escape
//!   parser sees it: a sequence is passed on only once it completes, only if a
//!   strict decoder accepts it (no overlongs, surrogates, or code points past
//!   U+10FFFF: C0, C1 and F5..FF are never leads; E0, ED, F0 and F4 constrain
//!   the second byte), and only if it encodes U+00A0 or above (the one
//!   well-formed encoding of U+0080..=U+009F is `C2 80..=9F`). A stray
//!   continuation byte, an invalid lead, an interrupted sequence are dropped
//!   whole, and the byte that interrupted it is judged afresh. A well-formed
//!   stream has exactly one decoding, so a lenient decoder cannot read an
//!   overlong `C0 9B` as ESC or `C1 9D` as `]` here: those never get out.
//!   `ŝ` (C5 9D) is text and passes. This assumes a UTF-8 terminal; a Latin-1
//!   terminal reads the byte 0x9D inside `ŝ` as OSC, which this does not cover.
//! - **A dropped sequence becomes ST (`ESC \`).** The ESC that began it would,
//!   unfiltered, have ended any string the terminal had open (a kept title,
//!   say); ST does exactly that and is a no-op at ground, so the terminal's
//!   view of where strings end matches the unfiltered stream's.
//! - **Bounded memory.** Drop or keep is decided from the selector prefix alone
//!   (at most a few bytes plus a counter), and a UTF-8 sequence holds at most
//!   3 bytes; a dropped payload is discarded as it streams, never buffered. Chunk boundaries anywhere do not change the
//!   result: all of it is state.
//!
//! What still passes (documented as "the same trust as ssh to an untrusted
//! host"): titles (OSC 0/1/2), hyperlinks (OSC 8, whose text can lie about its
//! target), colors, shell-integration marks, CSI sequences, and whatever
//! parser bugs a given emulator has.

/// OSC selectors dropped, and why. Compared numerically: xterm parses the
/// selector with `atoi`, so `052` is 52.
const BLOCKED_OSC: &[(u32, &str)] = &[
    (
        52,
        "clipboard write/read (xterm, iTerm2, Ghostty, kitty, WezTerm)",
    ),
    (5522, "kitty clipboard protocol"),
    (
        1337,
        "iTerm2 proprietary: File= transfer, CopyToClipboard, SetUserVar",
    ),
    (5113, "kitty file transfer"),
    (
        9,
        "desktop notification (iTerm2, ConEmu, Ghostty) — spoofs host UI",
    ),
    (99, "kitty desktop notification — spoofs host UI"),
    (777, "rxvt/Ghostty desktop notification — spoofs host UI"),
];

/// DCS bodies dropped, matched at the start of the string.
/// - `tmux;` is tmux's passthrough wrapper: a host-side tmux with
///   `allow-passthrough` would unwrap and forward a blocked OSC inside it.
/// - `1000p` starts iTerm2's tmux `-CC` integration, which lets the remote
///   end open windows and tabs in the operator's terminal.
const BLOCKED_DCS: &[&[u8]] = &[b"tmux;", b"1000p"];

/// A selector longer than any blocked one is dropped rather than kept: a
/// parser that wraps an oversized number could alias it onto a blocked value.
const MAX_SELECTOR_DIGITS: usize = 5;
/// Leading zeros beyond this are no legitimate use; fail closed.
const MAX_LEADING_ZEROS: usize = 16;

const ESC: u8 = 0x1b;
const ST: &[u8] = b"\x1b\\";
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;

#[derive(Debug)]
enum State {
    Ground,
    /// Saw ESC at ground level; the ESC is held, not yet written.
    Esc,
    /// Saw `ESC ]`; collecting the numeric selector. Nothing written yet.
    OscSelector {
        zeros: usize,
        digits: Vec<u8>,
    },
    /// Inside a dropped OSC: discard until BEL, CAN, SUB or ESC.
    OscDrop,
    /// Inside a dropped OSC, saw ESC: `\` completes ST, anything else ends
    /// the string and begins a new escape.
    OscDropEsc,
    /// Saw `ESC P`; matching the start of the body against `BLOCKED_DCS`.
    DcsPrefix {
        zeros: usize,
        body: Vec<u8>,
    },
    /// Inside a dropped DCS: discard until CAN, SUB or ESC.
    DcsDrop,
    DcsDropEsc,
}

/// Streaming filter: feed every output chunk through [`OutputFilter::push`].
#[derive(Debug)]
pub struct OutputFilter {
    state: State,
    /// The UTF-8 sequence in progress: its bytes so far (`utf8_len` of them)
    /// and how many more it needs. Nothing of it is written until it is whole.
    utf8: [u8; 4],
    utf8_len: u8,
    utf8_need: u8,
}

impl Default for OutputFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputFilter {
    pub fn new() -> Self {
        Self {
            state: State::Ground,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
        }
    }

    /// Filter `input`, appending what may reach the terminal to `out`.
    pub fn push(&mut self, input: &[u8], out: &mut Vec<u8>) {
        for &b in input {
            self.decode(b, out);
        }
    }

    /// The strict UTF-8 gate in front of the escape parser (module docs):
    /// ASCII goes straight through; a multi-byte sequence goes through whole
    /// once it is complete, well-formed, and not a C1 code point; anything
    /// else is dropped.
    fn decode(&mut self, b: u8, out: &mut Vec<u8>) {
        if self.utf8_need > 0 {
            let (lo, hi) = if self.utf8_len == 1 {
                second_byte_range(self.utf8[0])
            } else {
                (0x80, 0xbf)
            };
            if (lo..=hi).contains(&b) {
                self.utf8[usize::from(self.utf8_len)] = b;
                self.utf8_len += 1;
                self.utf8_need -= 1;
                if self.utf8_need == 0 {
                    let seq = self.utf8;
                    let len = usize::from(self.utf8_len);
                    self.utf8_len = 0;
                    // `C2 80..=9F` is the one well-formed encoding of a C1
                    // code point (U+0080..=U+009F).
                    if !(len == 2 && seq[0] == 0xc2 && seq[1] < 0xa0) {
                        for &x in &seq[..len] {
                            self.step(x, out);
                        }
                    }
                }
                return;
            }
            // Malformed or interrupted: drop what was held and judge this
            // byte afresh, as a strict decoder does.
            self.utf8_len = 0;
            self.utf8_need = 0;
        }
        let need = match b {
            0x00..=0x7f => {
                self.step(b, out);
                return;
            }
            0xc2..=0xdf => 1,
            0xe0..=0xef => 2,
            0xf0..=0xf4 => 3,
            // A stray continuation byte (raw 8-bit C1 among them), or a byte
            // that never starts a well-formed sequence (C0, C1, F5..FF).
            _ => return,
        };
        self.utf8[0] = b;
        self.utf8_len = 1;
        self.utf8_need = need;
    }

    fn step(&mut self, b: u8, out: &mut Vec<u8>) {
        match std::mem::replace(&mut self.state, State::Ground) {
            State::Ground => {
                if b == ESC {
                    self.state = State::Esc;
                } else {
                    out.push(b);
                }
            }
            State::Esc => match b {
                b']' => {
                    self.state = State::OscSelector {
                        zeros: 0,
                        digits: Vec::new(),
                    }
                }
                b'P' => {
                    self.state = State::DcsPrefix {
                        zeros: 0,
                        body: Vec::new(),
                    }
                }
                ESC => {
                    // `ESC ESC`: the first is superseded; write it and hold
                    // the second.
                    out.push(ESC);
                    self.state = State::Esc;
                }
                _ => {
                    out.extend_from_slice(&[ESC, b]);
                }
            },
            State::OscSelector { zeros, mut digits } => {
                if b.is_ascii_digit() && !(b == b'0' && digits.is_empty()) {
                    digits.push(b);
                    if digits.len() > MAX_SELECTOR_DIGITS {
                        out.extend_from_slice(ST);
                        self.state = State::OscDrop;
                    } else {
                        self.state = State::OscSelector { zeros, digits };
                    }
                } else if b == b'0' {
                    if zeros + 1 > MAX_LEADING_ZEROS {
                        out.extend_from_slice(ST);
                        self.state = State::OscDrop;
                    } else {
                        self.state = State::OscSelector {
                            zeros: zeros + 1,
                            digits,
                        };
                    }
                } else if osc_selector_blocked(&digits) {
                    out.extend_from_slice(ST);
                    self.state = State::OscDrop;
                    self.step(b, out);
                } else {
                    out.extend_from_slice(&[ESC, b']']);
                    out.extend(std::iter::repeat_n(b'0', zeros));
                    out.extend_from_slice(&digits);
                    // A kept string needs no tracking (module docs): its body
                    // is ground bytes and its first ESC is judged afresh.
                    self.step(b, out);
                }
            }
            State::OscDrop => match b {
                BEL | CAN | SUB => {}
                ESC => self.state = State::OscDropEsc,
                _ => self.state = State::OscDrop,
            },
            State::OscDropEsc => {
                if b != b'\\' {
                    // The string ended at the ESC; it begins a new escape.
                    self.state = State::Esc;
                    self.step(b, out);
                }
            }
            State::DcsPrefix { zeros, mut body } => {
                if matches!(b, ESC | CAN | SUB) {
                    write_dcs_head(zeros, &body, out);
                    self.step(b, out);
                    return;
                }
                if b == b'0' && body.is_empty() {
                    if zeros + 1 > MAX_LEADING_ZEROS {
                        // Fail closed, as for an OSC selector: a parameter
                        // parser ignores any number of zeros before `1000p`.
                        out.extend_from_slice(ST);
                        self.state = State::DcsDrop;
                    } else {
                        self.state = State::DcsPrefix {
                            zeros: zeros + 1,
                            body,
                        };
                    }
                    return;
                }
                body.push(b);
                // `tmux;` must start the body exactly; `1000p` may carry the
                // leading zeros a numeric parameter parser ignores.
                let candidates = BLOCKED_DCS
                    .iter()
                    .filter(|p| zeros == 0 || p.first().is_some_and(u8::is_ascii_digit));
                let mut any_prefix = false;
                for pat in candidates {
                    if body.as_slice() == *pat {
                        out.extend_from_slice(ST);
                        self.state = State::DcsDrop;
                        return;
                    }
                    any_prefix |= pat.starts_with(&body);
                }
                if any_prefix {
                    self.state = State::DcsPrefix { zeros, body };
                } else {
                    write_dcs_head(zeros, &body, out);
                }
            }
            State::DcsDrop => match b {
                CAN | SUB => {}
                ESC => self.state = State::DcsDropEsc,
                _ => self.state = State::DcsDrop,
            },
            State::DcsDropEsc => {
                if b != b'\\' {
                    self.state = State::Esc;
                    self.step(b, out);
                }
            }
        }
    }
}

/// The second byte a strict decoder accepts after `lead` (Unicode Table 3-7):
/// E0 and F0 exclude overlongs, ED excludes surrogates, F4 excludes code
/// points past U+10FFFF.
fn second_byte_range(lead: u8) -> (u8, u8) {
    match lead {
        0xe0 => (0xa0, 0xbf),
        0xed => (0x80, 0x9f),
        0xf0 => (0x90, 0xbf),
        0xf4 => (0x80, 0x8f),
        _ => (0x80, 0xbf),
    }
}

fn osc_selector_blocked(digits: &[u8]) -> bool {
    // Digits only, at most MAX_SELECTOR_DIGITS long: fits in u32.
    let value = digits
        .iter()
        .fold(0u32, |acc, d| acc * 10 + u32::from(d - b'0'));
    !digits.is_empty() && BLOCKED_OSC.iter().any(|(sel, _)| *sel == value)
}

fn write_dcs_head(zeros: usize, body: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&[ESC, b'P']);
    out.extend(std::iter::repeat_n(b'0', zeros));
    out.extend_from_slice(body);
}
