// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Host-side filter for `sandbox attach` output.
//!
//! The bytes a sandbox prints reach the operator's NATIVE terminal emulator,
//! and the program printing them is, by design, an untrusted agent. Some
//! escape sequences make a terminal act on the host rather than draw text:
//! write the clipboard (an agent could plant a command for the operator to
//! paste into a host shell), receive a file, read a host file by path (kitty's
//! graphics protocol), raise a desktop notification that looks like the
//! host's own, drive a host-side tmux or iTerm2. The app's xterm.js pane
//! loads no addon for any of these; this filter gives the CLI the same footing
//! by dropping them before they are written. Everything else that is
//! well-formed UTF-8 passes byte-for-byte, with the exceptions below.
//!
//! The parser model is DEC's VT500 state machine (vt100.net/emu/dec_ansi_parser)
//! as vte, tmux and xterm implement it, and the safety argument follows it:
//! - **Every ESC is examined from ground level.** A DEC parser ends any
//!   OSC/DCS/SOS/PM/APC string at ESC (`ESC \` is ST) and starts a new escape
//!   there, so this filter does the same. A string we let through therefore
//!   needs no tracking: its body is non-ESC bytes, none of which can start a
//!   sequence, and its first ESC is judged afresh. (This is also why tmux's
//!   `ESC ESC` doubling is NOT treated as an escaped ESC: a terminal ends the
//!   DCS there and runs what follows.)
//! - **What the parser ignores, the filter ignores — and does not forward.**
//!   Inside an escape a DEC parser executes C0 controls in place and ignores
//!   DEL, staying in the escape: `ESC LF ] 52` is an OSC 52. So in that state
//!   the filter writes a C0 ahead of the ESC it holds (the terminal executes it
//!   either way) and drops DEL. Inside an OSC selector or a DCS prefix the
//!   parser ignores C0 and DEL: `ESC ] 5 NUL 2` is OSC 52, `ESC P LF tmux;` is
//!   tmux's wrapper. There the filter drops them, so what it writes is exactly
//!   the contiguous selector or prefix it judged.
//! - **Ambiguity fails closed.** vte and tmux skip a non-ASCII character inside
//!   an escape (`ESC é ] 52` is an OSC 52), so it ends the escape as ST and is
//!   dropped. A non-ASCII character in a selector or DCS prefix, an OSC whose
//!   first byte is neither a digit nor a letter (`atoi` skips the blank in
//!   `ESC ] SP 52`), a selector too long or too zero-padded to judge, or a DCS
//!   parameter run past its bound: each drops the whole string.
//! - **SOS, PM and APC strings are dropped whole.** kitty's graphics protocol
//!   is an APC (`ESC _ G … t=f;<path>`): it makes kitty, Ghostty, WezTerm and
//!   Konsole read a HOST file by a path the sandbox chooses, and it paints
//!   images over the screen. Inline images therefore need `--raw-output`.
//! - **A DCS is judged on its final byte and the start of its body**, after a
//!   bounded run of parameter and intermediate bytes (0x20..=0x3F), because a
//!   DEC parser collects those before the final byte: `ESC P 0 tmux;` is a tmux
//!   wrapper. tmux also unescapes `ESC x` to `x` inside a DCS body, so an ESC
//!   before the body is judged fails closed too.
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
//! - **Bounded memory.** Drop or keep is decided from a bounded prefix (an OSC
//!   selector of at most 5 digits plus a zero counter; a DCS head of at most
//!   `MAX_DCS_PARAM_BYTES` parameter bytes, its final byte and 6 body bytes),
//!   and a UTF-8 sequence holds at most 3 bytes; a dropped payload is
//!   discarded as it streams, never buffered. Chunk boundaries anywhere do not
//!   change the result: all of it is state.
//!
//! What still passes (documented as "the same trust as ssh to an untrusted
//! host"): titles (OSC 0/1/2, and a host tmux's window name), hyperlinks (OSC
//! 8, whose text can lie about its target), the working-directory report (OSC
//! 7, which steers where a terminal opens its next tab), colors,
//! shell-integration marks, CSI sequences, other DCS strings, and whatever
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
        "desktop notification (iTerm2, ConEmu, Ghostty) — spoofs host UI; \
         ConEmu's 9;4 progress goes with it",
    ),
    (99, "kitty desktop notification — spoofs host UI"),
    (777, "rxvt/Ghostty desktop notification — spoofs host UI"),
];

/// A selector longer than any blocked one is dropped rather than kept.
const MAX_SELECTOR_DIGITS: usize = 5;
/// A selector at or past 2^16 is dropped: a parser that keeps it in a `u16`
/// and wraps would alias 65588 onto 52.
const SELECTOR_LIMIT: u32 = 1 << 16;
/// Leading zeros beyond this are no legitimate use; fail closed.
const MAX_LEADING_ZEROS: usize = 16;

/// DCS strings dropped, by final byte and the start of the body after it
/// (the parameter and intermediate bytes before the final are skipped):
/// - final `p`, any body: iTerm2's tmux `-CC` integration is `DCS 1000 p`,
///   which lets the remote end open windows and tabs in the operator's
///   terminal. Its parameter parsing is not ours to guess (`;1000`, `>1000`,
///   `1;1000`), so every `p`-final DCS goes, ReGIS (`DCS … p`) and DECRSTS
///   (`DCS … $ p`) with it; `--raw-output` keeps them.
/// - final `t`, body `mux;`: tmux's passthrough wrapper (tmux matches the
///   collected string from the final byte, `tmux;`). A host-side tmux with
///   `allow-passthrough` would unwrap and forward a blocked OSC inside it.
/// - final `@`, body `kitty-`: kitty's own DCS family, among them remote
///   control (`@kitty-cmd`), which can launch host processes when
///   `allow_remote_control` is on.
const BLOCKED_DCS: &[(u8, &[u8])] = &[(b'p', b""), (b't', b"mux;"), (b'@', b"kitty-")];

/// Parameter and intermediate bytes held before a DCS final byte. No
/// legitimate DCS carries more (sixel's are `P1;P2;P3`); past it, fail closed.
const MAX_DCS_PARAM_BYTES: usize = 32;

const ESC: u8 = 0x1b;
const ST: &[u8] = b"\x1b\\";
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const DEL: u8 = 0x7f;

#[derive(Debug)]
enum State {
    Ground,
    /// Saw ESC; the ESC is held, not yet written.
    Esc,
    /// Saw `ESC ]`; collecting the numeric selector. Nothing written yet.
    OscSelector {
        zeros: usize,
        digits: Vec<u8>,
    },
    /// Inside a dropped OSC: discard until BEL, CAN, SUB or ESC.
    OscDrop,
    /// Saw `ESC P`; collecting parameter/intermediate bytes until the final
    /// byte. Nothing written yet.
    DcsParams {
        head: Vec<u8>,
    },
    /// Saw a DCS final byte that can begin a blocked string; matching the
    /// body against `rest`. Nothing written yet.
    DcsBody {
        head: Vec<u8>,
        rest: &'static [u8],
    },
    /// Inside a dropped DCS, SOS, PM or APC string: discard until CAN, SUB or
    /// ESC.
    StringDrop,
    /// Inside a dropped string, saw ESC: `\` completes ST, anything else ends
    /// the string and begins a new escape.
    DropEsc,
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
                        self.step_char(&seq[..len], out);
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

    /// One complete, well-formed character at or above U+00A0.
    fn step_char(&mut self, seq: &[u8], out: &mut Vec<u8>) {
        match std::mem::replace(&mut self.state, State::Ground) {
            State::Ground => out.extend_from_slice(seq),
            // vte and tmux skip it and stay in the escape, so `ESC é ] 52` is
            // an OSC 52. End the escape here instead: ST in place of the ESC
            // (it still closes any open string), the character dropped.
            State::Esc | State::DropEsc => out.extend_from_slice(ST),
            // Inside a selector or a DCS prefix a parser may skip it or keep
            // it; either reading is possible, so the string goes.
            State::OscSelector { .. } => {
                out.extend_from_slice(ST);
                self.state = State::OscDrop;
            }
            State::DcsParams { .. } | State::DcsBody { .. } => {
                out.extend_from_slice(ST);
                self.state = State::StringDrop;
            }
            s @ (State::OscDrop | State::StringDrop) => self.state = s,
        }
    }

    /// One ASCII byte (0x00..=0x7F).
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
                b'P' => self.state = State::DcsParams { head: Vec::new() },
                // SOS, PM, APC: dropped whole (module docs).
                b'X' | b'^' | b'_' => {
                    out.extend_from_slice(ST);
                    self.state = State::StringDrop;
                }
                ESC => {
                    // `ESC ESC`: the first is superseded; write it and hold
                    // the second.
                    out.push(ESC);
                    self.state = State::Esc;
                }
                // A DEC parser executes a C0 in place and stays in the
                // escape; write it ahead of the held ESC.
                _ if is_inert_c0(b) => {
                    out.push(b);
                    self.state = State::Esc;
                }
                // Ignored by a DEC parser, which stays in the escape.
                DEL => self.state = State::Esc,
                // CAN and SUB abort to ground; everything else is a kept
                // escape (CSI introducer, intermediate, final).
                _ => out.extend_from_slice(&[ESC, b]),
            },
            State::OscSelector { zeros, mut digits } => match b {
                b'0' if digits.is_empty() => {
                    if zeros + 1 > MAX_LEADING_ZEROS {
                        self.drop_osc(None, out);
                    } else {
                        self.state = State::OscSelector {
                            zeros: zeros + 1,
                            digits,
                        };
                    }
                }
                b'0'..=b'9' => {
                    digits.push(b);
                    if digits.len() > MAX_SELECTOR_DIGITS {
                        self.drop_osc(None, out);
                    } else {
                        self.state = State::OscSelector { zeros, digits };
                    }
                }
                // Ignored inside an OSC string; dropped so the selector
                // written is the contiguous one judged.
                _ if (is_inert_c0(b) && b != BEL) || b == DEL => {
                    self.state = State::OscSelector { zeros, digits };
                }
                // The selector's first byte is a digit, a letter (xterm's
                // `OSC I`/`L`/`l`, the Linux console's `OSC P`/`R`) or a
                // terminator. Anything else (a blank `atoi` skips, a sign)
                // fails closed.
                _ if zeros == 0
                    && digits.is_empty()
                    && !b.is_ascii_alphabetic()
                    && !matches!(b, BEL | CAN | SUB | ESC) =>
                {
                    self.drop_osc(None, out);
                }
                _ if osc_selector_blocked(&digits) => self.drop_osc(Some(b), out),
                _ => {
                    out.extend_from_slice(&[ESC, b']']);
                    out.extend(std::iter::repeat_n(b'0', zeros));
                    out.extend_from_slice(&digits);
                    // A kept string needs no tracking (module docs): its body
                    // is ground bytes and its first ESC is judged afresh.
                    self.step(b, out);
                }
            },
            State::OscDrop => match b {
                BEL | CAN | SUB => {}
                ESC => self.state = State::DropEsc,
                _ => self.state = State::OscDrop,
            },
            State::DcsParams { mut head } => match b {
                ESC | CAN | SUB => {
                    // Ended before a final byte: no DCS was dispatched.
                    write_dcs_head(&head, out);
                    self.step(b, out);
                }
                // Ignored before the final byte (BEL included: it ends an
                // OSC, never a DCS).
                _ if is_inert_c0(b) || b == DEL => self.state = State::DcsParams { head },
                0x20..=0x3f => {
                    head.push(b);
                    if head.len() > MAX_DCS_PARAM_BYTES {
                        out.extend_from_slice(ST);
                        self.state = State::StringDrop;
                    } else {
                        self.state = State::DcsParams { head };
                    }
                }
                _ => {
                    // 0x40..=0x7E: the final byte.
                    head.push(b);
                    match BLOCKED_DCS.iter().find(|(f, _)| *f == b).map(|(_, r)| *r) {
                        Some([]) => {
                            out.extend_from_slice(ST);
                            self.state = State::StringDrop;
                        }
                        Some(rest) => self.state = State::DcsBody { head, rest },
                        None => write_dcs_head(&head, out),
                    }
                }
            },
            State::DcsBody { mut head, rest } => match b {
                // tmux unescapes `ESC x` to `x` inside a DCS body, so
                // `ESC P tmux ESC ;` is its wrapper there. Fail closed; the
                // ESC then begins a new escape, as in a DEC parser.
                ESC => {
                    out.extend_from_slice(ST);
                    self.state = State::Esc;
                }
                CAN | SUB => {
                    write_dcs_head(&head, out);
                    self.step(b, out);
                }
                // Dropped while matching, so a C0 a parser might skip cannot
                // split the match (tmux keeps it: stricter is the safe side).
                _ if is_inert_c0(b) || b == DEL => self.state = State::DcsBody { head, rest },
                _ if b == rest[0] => {
                    head.push(b);
                    if rest.len() == 1 {
                        out.extend_from_slice(ST);
                        self.state = State::StringDrop;
                    } else {
                        self.state = State::DcsBody {
                            head,
                            rest: &rest[1..],
                        };
                    }
                }
                _ => {
                    write_dcs_head(&head, out);
                    self.step(b, out);
                }
            },
            State::StringDrop => match b {
                CAN | SUB => {}
                ESC => self.state = State::DropEsc,
                _ => self.state = State::StringDrop,
            },
            State::DropEsc => {
                if b != b'\\' {
                    // The string ended at the ESC; it begins a new escape.
                    self.state = State::Esc;
                    self.step(b, out);
                }
            }
        }
    }

    /// Drop the OSC being judged: ST now, then discard its body. `then` is the
    /// byte that ended the selector, which may also end the string.
    fn drop_osc(&mut self, then: Option<u8>, out: &mut Vec<u8>) {
        out.extend_from_slice(ST);
        self.state = State::OscDrop;
        if let Some(b) = then {
            self.step(b, out);
        }
    }
}

/// The C0 controls a DEC parser executes (in an escape) or ignores (in a
/// string prefix) without leaving the state: all but CAN, SUB and ESC.
fn is_inert_c0(b: u8) -> bool {
    matches!(b, 0x00..=0x17 | 0x19 | 0x1c..=0x1f)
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
    !digits.is_empty()
        && (value >= SELECTOR_LIMIT || BLOCKED_OSC.iter().any(|(sel, _)| *sel == value))
}

fn write_dcs_head(head: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&[ESC, b'P']);
    out.extend_from_slice(head);
}
