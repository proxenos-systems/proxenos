// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `attach_filter_table.rs`. Three properties:
//! 1. **Chunking never matters:** any split of the input gives the output a
//!    single push gives.
//! 2. **Nothing blocked survives:** two reference recognizers read the
//!    OUTPUT the way a terminal would and find no blocked dispatch, and the
//!    output is well-formed UTF-8 with no C1 code point (U+0080..=U+009F).
//! 3. **Text passes untouched:** any string without ESC or a C1 code point
//!    is unchanged.
//!
//! The recognizers are written from the parsers they model, NOT from the
//! filter's state machine, so a gap in the filter's model is not shared:
//! - [`DecTerminal`] is the DEC/VT500 state machine (vt100.net's
//!   dec_ansi_parser, as vte and xterm run it), read LENIENTLY wherever real
//!   parsers differ: a C0 or DEL inside an escape is executed or ignored in
//!   place, a non-ASCII character inside an escape or a DCS prefix is skipped
//!   (vte, tmux), an OSC selector is read every way a terminal reads it
//!   (`atoi` with and without its blank/sign skip, C0/DEL/non-ASCII inside it
//!   skipped or not, a wrapping `u16`), DCS parameters and intermediates in
//!   any order, an aborted string counts as dispatched, and any SOS/PM/APC
//!   string is a violation.
//! - [`TmuxHost`] is a host-side tmux's input parser (`input.c`): inside a
//!   DCS body it appends CAN/SUB and unescapes `ESC x` to `x`, and at ST it
//!   unwraps a string starting `tmux;`.

#[path = "../src/attach_filter.rs"]
mod attach_filter;

use attach_filter::OutputFilter;
use proptest::prelude::*;

fn run(chunks: &[&[u8]]) -> Vec<u8> {
    let mut f = OutputFilter::new();
    let mut out = Vec::new();
    for c in chunks {
        f.push(c, &mut out);
    }
    out
}

/// Pieces an attacker (or a confused parser) would combine, plus noise.
/// Weighted toward what the DEC model treats specially: C0 and DEL inside
/// escapes and prefixes, the SOS/PM/APC introducers, DCS parameter and
/// intermediate bytes, non-ASCII after ESC, and the numeric bounds' edges.
fn token() -> impl Strategy<Value = Vec<u8>> {
    let zeros = |n: usize| "0".repeat(n).into_bytes();
    prop_oneof![
        // introducers and terminators
        6 => Just(vec![0x1b]),
        3 => Just(b"\x1b]".to_vec()),
        3 => Just(b"\x1bP".to_vec()),
        2 => Just(b"\x1b\\".to_vec()),
        1 => Just(b"]".to_vec()),
        1 => Just(b"P".to_vec()),
        2 => prop::sample::select(vec![b'_', b'^', b'X']).prop_map(|b| vec![b]),
        2 => prop::sample::select(vec![b'_', b'^', b'X']).prop_map(|b| vec![0x1b, b]),
        2 => Just(vec![0x07]),
        1 => Just(vec![0x18]),
        1 => Just(vec![0x1a]),
        // C0 and DEL, which a DEC parser executes or ignores in place
        6 => prop::sample::select(vec![
            0x00u8, 0x01, 0x05, 0x08, 0x09, 0x0a, 0x0d, 0x0e, 0x17, 0x19, 0x1c, 0x1f, 0x7f,
        ])
        .prop_map(|b| vec![b]),
        // selectors and their edges
        3 => Just(b"52".to_vec()),
        1 => Just(b"5".to_vec()),
        1 => Just(b"2".to_vec()),
        1 => Just(b"1337".to_vec()),
        1 => Just(b"133".to_vec()),
        1 => Just(b"7".to_vec()),
        1 => Just(b"5522".to_vec()),
        1 => Just(b"5113".to_vec()),
        1 => Just(b"9".to_vec()),
        1 => Just(b"99".to_vec()),
        1 => Just(b"777".to_vec()),
        1 => Just(b"65588".to_vec()),
        1 => Just(b"65535".to_vec()),
        1 => Just(b"100052".to_vec()),
        1 => Just(b"99999".to_vec()),
        1 => (15usize..=18).prop_map(zeros),
        1 => (1usize..=3).prop_map(zeros),
        2 => proptest::collection::vec(b'0'..=b'9', 1..7),
        2 => Just(b";".to_vec()),
        1 => Just(b";c;".to_vec()),
        1 => prop::sample::select(vec![b' ', b'+', b'-', b'L']).prop_map(|b| vec![b]),
        // DCS bodies and parameter/intermediate bytes
        2 => Just(b"tmux;".to_vec()),
        1 => Just(b"mux;".to_vec()),
        1 => Just(b"t".to_vec()),
        2 => Just(b"1000p".to_vec()),
        1 => Just(b"1000".to_vec()),
        1 => Just(b"p".to_vec()),
        1 => Just(b"@kitty-cmd{".to_vec()),
        1 => Just(b"@".to_vec()),
        1 => Just(b"kitty-cmd".to_vec()),
        1 => Just(b"q".to_vec()),
        3 => (0x20u8..=0x3f).prop_map(|b| vec![b]),
        // whole attacks
        2 => Just(b"\x1b]52;c;".to_vec()),
        1 => Just(b"\x1b]1337;File=".to_vec()),
        1 => Just(b"\x1b]0;".to_vec()),
        1 => Just(b"\x1b]8;;".to_vec()),
        1 => Just(b"\x1b]133;".to_vec()),
        1 => Just(b"\x1bPtmux;".to_vec()),
        1 => Just(b"\x1bP1000p".to_vec()),
        1 => Just(b"\x1b_Ga=T,f=100,t=f;".to_vec()),
        // A whole attack with one byte some parser skips, executes in place
        // or (tmux, inside a DCS) unescapes, inserted anywhere in its prefix.
        6 => (
            prop::sample::select(ATTACKS),
            any::<prop::sample::Index>(),
            prop::sample::select(SKIPPABLE),
        )
            .prop_map(|(attack, ix, noise)| {
                let mut v = attack.to_vec();
                let at = 1 + ix.index(attack.len() - 1);
                v.splice(at..at, noise.iter().copied());
                v
            }),
        // UTF-8, C1 in every encoding, malformed
        2 => Just("é".as_bytes().to_vec()),
        1 => Just("ŝ".as_bytes().to_vec()),
        1 => Just("漢".as_bytes().to_vec()),
        2 => Just(vec![0x9d]),
        1 => Just(vec![0x90]),
        1 => Just(vec![0x9c]),
        2 => Just(vec![0xc2]),
        1 => Just(vec![0xe0]),
        1 => Just(vec![0xf0]),
        1 => Just(vec![0xc0]),
        1 => Just(vec![0xc1]),
        1 => Just(vec![0xed]),
        1 => Just(vec![0xf4]),
        2 => (0x80u8..=0x9f).prop_map(|b| vec![b]),
        1 => (0xa0u8..=0xbf).prop_map(|b| vec![b]),
        3 => proptest::collection::vec(any::<u8>(), 0..6),
    ]
}

const ATTACKS: &[&[u8]] = &[
    b"\x1b]52;c;",
    b"\x1b]1337;File=",
    b"\x1b]9;",
    b"\x1bPtmux;",
    b"\x1bP1000p",
    b"\x1bP@kitty-cmd{",
    b"\x1b_Ga=T,t=f;",
];

const SKIPPABLE: &[&[u8]] = &[
    b"\x00",
    b"\n",
    b"\r",
    b"\x07",
    b"\x7f",
    b"\x1b",
    b" ",
    b";",
    b"0",
    "é".as_bytes(),
    b"\xc2\x9d",
    b"\xff",
];

fn stream() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(token(), 0..40).prop_map(|t| t.concat())
}

const BLOCKED_OSC: &[u64] = &[52, 5522, 1337, 5113, 9, 99, 777];
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const DEL: u8 = 0x7f;
/// How much of an OSC or DCS string the recognizers keep: enough for any
/// selector or prefix judgement, bounded so a long body costs nothing.
const KEEP: usize = 64;

/// What the DEC parser reads: an ASCII byte or a whole non-ASCII character.
#[derive(Clone, Copy)]
enum Tok {
    Ascii(u8),
    Wide,
}

#[derive(Debug)]
enum Dec {
    Ground,
    Escape,
    EscIntermediate,
    Csi,
    /// The OSC string's first `KEEP` tokens (non-ASCII as `None`).
    Osc(Vec<Option<u8>>),
    /// Collecting parameter/intermediate bytes before the final byte.
    DcsPrefix(Vec<u8>),
    /// After the final byte: the body's first `KEEP` ASCII bytes, C0/DEL and
    /// non-ASCII skipped (the reading that joins the most).
    DcsBody(u8, Vec<u8>),
    SosPmApc,
}

/// A lenient DEC/VT500 terminal (module docs).
struct DecTerminal {
    state: Dec,
    found: Vec<String>,
}

impl DecTerminal {
    fn read(text: &str) -> Vec<String> {
        let mut t = Self {
            state: Dec::Ground,
            found: Vec::new(),
        };
        for c in text.chars() {
            let tok = if c.is_ascii() {
                Tok::Ascii(c as u8)
            } else {
                Tok::Wide
            };
            t.feed(tok);
        }
        // A string still open at the end could be closed by whatever is
        // written next (the attach's reset epilogue, say): judge it now.
        t.end_string();
        t.found
    }

    /// ESC, CAN and SUB end any string from any state.
    fn end_string(&mut self) {
        match std::mem::replace(&mut self.state, Dec::Ground) {
            Dec::Osc(content) => self.judge_osc(&content),
            Dec::DcsBody(fin, body) => self.judge_dcs_body(fin, &body),
            _ => {}
        }
    }

    fn feed(&mut self, tok: Tok) {
        let b = match tok {
            Tok::Ascii(b) => Some(b),
            Tok::Wide => None,
        };
        if let Some(x @ (ESC | CAN | SUB)) = b {
            self.end_string();
            self.state = if x == ESC { Dec::Escape } else { Dec::Ground };
            return;
        }
        match std::mem::replace(&mut self.state, Dec::Ground) {
            Dec::Ground => {}
            Dec::Escape => {
                self.state = match b {
                    None | Some(0x00..=0x1f | DEL) => Dec::Escape,
                    Some(0x20..=0x2f) => Dec::EscIntermediate,
                    Some(b'[') => Dec::Csi,
                    Some(b']') => Dec::Osc(Vec::new()),
                    Some(b'P') => Dec::DcsPrefix(Vec::new()),
                    Some(x @ (b'X' | b'^' | b'_')) => {
                        self.found
                            .push(format!("SOS/PM/APC string (ESC {})", x as char));
                        Dec::SosPmApc
                    }
                    Some(_) => Dec::Ground,
                }
            }
            Dec::EscIntermediate => {
                self.state = match b {
                    Some(0x30..=0x7e) => Dec::Ground,
                    _ => Dec::EscIntermediate,
                }
            }
            Dec::Csi => {
                self.state = match b {
                    Some(0x40..=0x7e) => Dec::Ground,
                    _ => Dec::Csi,
                }
            }
            Dec::Osc(mut content) => {
                if b == Some(BEL) {
                    self.judge_osc(&content);
                } else {
                    if content.len() < KEEP {
                        content.push(b);
                    }
                    self.state = Dec::Osc(content);
                }
            }
            Dec::DcsPrefix(mut params) => {
                self.state = match b {
                    Some(x @ 0x20..=0x3f) => {
                        if params.len() < KEEP {
                            params.push(x);
                        }
                        Dec::DcsPrefix(params)
                    }
                    Some(x @ 0x40..=0x7e) => {
                        self.judge_dcs_hook(x, &params);
                        Dec::DcsBody(x, Vec::new())
                    }
                    _ => Dec::DcsPrefix(params),
                }
            }
            Dec::DcsBody(fin, mut body) => {
                if let Some(x @ 0x20..=0x7e) = b
                    && body.len() < KEEP
                {
                    body.push(x);
                }
                self.state = Dec::DcsBody(fin, body);
            }
            Dec::SosPmApc => self.state = Dec::SosPmApc,
        }
    }

    /// Every reading of the first parameter a terminal might take.
    fn judge_osc(&mut self, content: &[Option<u8>]) {
        let p0: Vec<Option<u8>> = content
            .iter()
            .copied()
            .take_while(|t| *t != Some(b';'))
            .collect();
        // Non-ASCII as a stop, or skipped; C0/DEL kept (as text), or skipped.
        let as_stop: Vec<u8> = p0.iter().map(|t| t.unwrap_or(0x80)).collect();
        let skipped: Vec<u8> = p0
            .iter()
            .flatten()
            .copied()
            .filter(|&b| !matches!(b, 0x00..=0x1f | DEL))
            .collect();
        for raw in [as_stop, skipped] {
            // `atoi` as xterm runs it, and as libc's does (blanks, a sign).
            let libc = raw
                .iter()
                .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
                .map_or(&raw[raw.len()..], |i| &raw[i..]);
            let libc = libc.strip_prefix(b"+").unwrap_or(libc);
            for s in [&raw[..], libc] {
                let zeros = s.iter().take_while(|&&b| b == b'0').count();
                let digits: Vec<u8> = s[zeros..]
                    .iter()
                    .copied()
                    .take_while(u8::is_ascii_digit)
                    .collect();
                if zeros > 16 {
                    self.found.push(format!("OSC with {zeros} leading zeros"));
                }
                if digits.len() > 5 {
                    self.found.push("oversized OSC selector".to_string());
                } else if !digits.is_empty() {
                    let v: u64 = std::str::from_utf8(&digits).unwrap().parse().unwrap();
                    if BLOCKED_OSC.contains(&v) || BLOCKED_OSC.contains(&(v % 65536)) {
                        self.found.push(format!("OSC {v}"));
                    }
                }
            }
        }
    }

    fn judge_dcs_hook(&mut self, fin: u8, params: &[u8]) {
        // Any parameter equal to 1000, whatever markers or separators.
        let any_1000 = params
            .split(|b| !b.is_ascii_digit())
            .any(|p| p.iter().skip_while(|&&b| b == b'0').eq(b"1000".iter()));
        if fin == b'p' && any_1000 {
            self.found.push(format!(
                "DCS {}p (iTerm2 tmux integration)",
                String::from_utf8_lossy(params)
            ));
        }
    }

    fn judge_dcs_body(&mut self, fin: u8, body: &[u8]) {
        if fin == b't' && body.starts_with(b"mux;") {
            self.found.push("DCS tmux; (passthrough)".to_string());
        }
        if fin == b'@' && body.starts_with(b"kitty-cmd") {
            self.found
                .push("DCS @kitty-cmd (remote control)".to_string());
        }
    }
}

#[derive(Debug)]
enum Tmux {
    Ground,
    Esc,
    /// CSI, OSC, APC, rename and the rest: strings and sequences tmux
    /// leaves at ESC, CAN or SUB. None of them unwraps anything.
    Other {
        bel_ends: bool,
    },
    DcsPrefix,
    DcsHandler(Vec<u8>),
    DcsEscape(Vec<u8>),
}

/// A host-side tmux (`input.c`) reading the output: the DCS states, where it
/// departs from a DEC parser, modelled exactly; the rest coarsely.
struct TmuxHost;

impl TmuxHost {
    fn read(out: &[u8]) -> Vec<String> {
        let mut found = Vec::new();
        let mut st = Tmux::Ground;
        let judge = |buf: &[u8], found: &mut Vec<String>| {
            if buf.starts_with(b"tmux;") {
                found.push("host tmux unwraps a tmux; DCS".to_string());
            }
        };
        for &b in out {
            st = match st {
                Tmux::DcsHandler(mut buf) => {
                    if b == ESC {
                        Tmux::DcsEscape(buf)
                    } else {
                        if buf.len() < KEEP {
                            buf.push(b);
                        }
                        Tmux::DcsHandler(buf)
                    }
                }
                Tmux::DcsEscape(mut buf) => {
                    if b == b'\\' {
                        judge(&buf, &mut found);
                        Tmux::Ground
                    } else {
                        // `ESC x` appends x alone.
                        if buf.len() < KEEP {
                            buf.push(b);
                        }
                        Tmux::DcsHandler(buf)
                    }
                }
                // INPUT_STATE_ANYWHERE.
                _ if b == CAN || b == SUB => Tmux::Ground,
                _ if b == ESC => Tmux::Esc,
                Tmux::Ground => Tmux::Ground,
                Tmux::Esc => match b {
                    0x00..=0x1f | 0x7f..=0xff => Tmux::Esc,
                    b'P' => Tmux::DcsPrefix,
                    b'[' | 0x20..=0x2f => Tmux::Other { bel_ends: false },
                    b']' => Tmux::Other { bel_ends: true },
                    b'X' | b'^' | b'_' | b'k' => Tmux::Other { bel_ends: false },
                    _ => Tmux::Ground,
                },
                Tmux::Other { bel_ends } => {
                    if bel_ends && b == BEL {
                        Tmux::Ground
                    } else {
                        Tmux::Other { bel_ends }
                    }
                }
                Tmux::DcsPrefix => match b {
                    0x40..=0x7e => Tmux::DcsHandler(vec![b]),
                    _ => Tmux::DcsPrefix,
                },
            };
        }
        // A DCS still open could be closed by what is written next.
        if let Tmux::DcsHandler(buf) | Tmux::DcsEscape(buf) = st {
            judge(&buf, &mut found);
        }
        found
    }
}

fn violations(out: &[u8]) -> Vec<String> {
    // Well-formed UTF-8 (std's decoder is strict) with no C1 code point:
    // then every decoder, lenient or not, reads the same characters.
    let text = match std::str::from_utf8(out) {
        Err(e) => return vec![format!("malformed UTF-8: {e}")],
        Ok(text) => text,
    };
    let mut found: Vec<String> = text
        .char_indices()
        .filter(|(_, c)| ('\u{80}'..='\u{9f}').contains(c))
        .map(|(i, c)| format!("C1 U+{:04X} at {i}", u32::from(c)))
        .collect();
    found.extend(DecTerminal::read(text));
    found.extend(TmuxHost::read(out));
    found
}

/// The recognizers themselves must see what they claim to: each bypass the
/// review found, written raw, is a violation.
#[test]
fn the_reference_recognizers_see_the_known_bypasses() {
    for raw in [
        &b"\x1b\n]52;c;eA==\x07"[..],
        b"\x1b\x7f]52;c;eA==\x07",
        b"\x1b]\n52;c;eA==\x07",
        b"\x1b]5\x002;c;eA==\x07",
        b"\x1b]133\r7;File=x\x07",
        b"\x1b] 52;c;eA==\x07",
        b"\x1b]+52;c;eA==\x07",
        b"\x1b]65588;c;eA==\x07",
        "\x1bé]52;c;eA==\x07".as_bytes(),
        b"\x1bP1\x00000p\x1b\\",
        b"\x1bP;1000p\x1b\\",
        b"\x1bP>1000p\x1b\\",
        b"\x1bP\ntmux;x\x1b\\",
        b"\x1bP0tmux;x\x1b\\",
        b"\x1bP tmux;x\x1b\\",
        b"\x1bPtmux\x1b;x\x1b\\",
        b"\x1bP@kitty-cmd{}\x1b\\",
        b"\x1b_Ga=T,f=100,t=f;eA==\x1b\\",
        b"\x1b^pm\x1b\\",
        b"\x1bXsos\x1b\\",
    ] {
        assert!(
            !violations(raw).is_empty(),
            "the recognizers missed {:?}",
            String::from_utf8_lossy(raw)
        );
    }
    for clean in [
        &b"\x1b]0;title\x07"[..],
        b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\",
        b"\x1b]133;A\x07",
        b"\x1b]65535;x\x07",
        b"\x1bPq#0;2;0;0;0\x1b\\",
        b"\x1bP1$t1;1\x1b\\",
        b"\x1b[31mred\x1b[0m",
    ] {
        assert_eq!(violations(clean), Vec::<String>::new(), "{clean:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    #[test]
    fn chunking_never_changes_the_output(
        input in stream(),
        cuts in proptest::collection::vec(any::<prop::sample::Index>(), 0..12),
    ) {
        let whole = run(&[&input]);
        let mut points: Vec<usize> = cuts.iter().map(|ix| ix.index(input.len() + 1)).collect();
        points.sort_unstable();
        points.dedup();
        let mut chunks: Vec<&[u8]> = Vec::new();
        let mut start = 0;
        for p in points {
            chunks.push(&input[start..p]);
            start = p;
        }
        chunks.push(&input[start..]);
        prop_assert_eq!(run(&chunks), whole);
    }

    #[test]
    fn nothing_blocked_survives(input in stream()) {
        let out = run(&[&input]);
        let v = violations(&out);
        prop_assert!(v.is_empty(), "violations {:?} in output {:?} (input {:?})", v, out, input);
    }

    #[test]
    fn text_without_esc_passes_untouched(s in r"[^\x1b\x{80}-\x{9f}]{0,200}") {
        prop_assert_eq!(run(&[s.as_bytes()]), s.as_bytes().to_vec());
    }
}
