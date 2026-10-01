// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `attach_filter_table.rs`. Three properties:
//! 1. **Chunking never matters:** any split of the input gives the output a
//!    single push gives.
//! 2. **Nothing blocked survives:** a reference recognizer over the OUTPUT
//!    finds no blocked OSC, no blocked DCS, and requires well-formed UTF-8
//!    with no C1 code point (U+0080..=U+009F, so no decoded U+009D/U+0090).
//! 3. **Text passes untouched:** any string without ESC or a C1 code point
//!    is unchanged.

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
fn token() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => Just(b"\x1b]52;c;".to_vec()),
        1 => Just(b"\x1b]052;".to_vec()),
        1 => Just(b"\x1b]1337;File=".to_vec()),
        1 => Just(b"\x1b]5522;".to_vec()),
        1 => Just(b"\x1b]9;".to_vec()),
        1 => Just(b"\x1b]0;".to_vec()),
        1 => Just(b"\x1b]8;;".to_vec()),
        1 => Just(b"\x1b]133;".to_vec()),
        2 => Just(b"\x1bPtmux;".to_vec()),
        1 => Just(b"\x1bP1000p".to_vec()),
        1 => Just(b"\x1bPq".to_vec()),
        3 => Just(vec![0x1b]),
        2 => Just(b"\x1b\\".to_vec()),
        2 => Just(vec![0x07]),
        1 => Just(vec![0x18]),
        1 => Just(vec![0x1a]),
        2 => Just(vec![0x9d]),
        1 => Just(vec![0x90]),
        1 => Just(vec![0x9c]),
        1 => Just("ŝ".as_bytes().to_vec()),
        2 => Just(vec![0xc2]),
        1 => Just(vec![0xe0]),
        1 => Just(vec![0xf0]),
        1 => Just(vec![0xc0]),
        1 => Just(vec![0xc1]),
        1 => Just(vec![0xed]),
        1 => Just(vec![0xf4]),
        2 => (0x80u8..=0x9f).prop_map(|b| vec![b]),
        1 => (0xa0u8..=0xbf).prop_map(|b| vec![b]),
        1 => Just(b"]".to_vec()),
        1 => Just(b"P".to_vec()),
        2 => proptest::collection::vec(b'0'..=b'9', 1..4),
        1 => Just(b";".to_vec()),
        3 => proptest::collection::vec(any::<u8>(), 0..6),
    ]
}

fn stream() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(token(), 0..40).prop_map(|t| t.concat())
}

const BLOCKED_OSC: &[u32] = &[52, 5522, 1337, 5113, 9, 99, 777];

/// Reference recognizer, written independently of the filter's state
/// machine: scan for `ESC ]` / `ESC P` and judge the selector the way a
/// lenient terminal would (skip leading zeros, read digits).
fn violations(out: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    for i in 0..out.len() {
        if out[i] != 0x1b || i + 1 >= out.len() {
            continue;
        }
        let rest = &out[i + 2..];
        match out[i + 1] {
            b']' => {
                let digits: Vec<u8> = rest
                    .iter()
                    .copied()
                    .skip_while(|&b| b == b'0')
                    .take_while(u8::is_ascii_digit)
                    .collect();
                if digits.len() > 5 {
                    found.push(format!("oversized OSC selector at {i}"));
                } else if !digits.is_empty() {
                    let v: u32 = std::str::from_utf8(&digits).unwrap().parse().unwrap();
                    if BLOCKED_OSC.contains(&v) {
                        found.push(format!("OSC {v} at {i}"));
                    }
                }
            }
            b'P' => {
                let zeros = rest.iter().take_while(|&&b| b == b'0').count();
                if zeros == 0 && rest.starts_with(b"tmux;") {
                    found.push(format!("DCS tmux; at {i}"));
                }
                if rest[zeros..].starts_with(b"1000p") {
                    found.push(format!("DCS 1000p at {i}"));
                }
            }
            _ => {}
        }
    }
    // Well-formed UTF-8 (std's decoder is strict) with no C1 code point:
    // then every decoder, lenient or not, reads the same characters.
    match std::str::from_utf8(out) {
        Err(e) => found.push(format!("malformed UTF-8: {e}")),
        Ok(text) => {
            for (i, c) in text.char_indices() {
                if ('\u{80}'..='\u{9f}').contains(&c) {
                    found.push(format!("C1 U+{:04X} at {i}", u32::from(c)));
                }
            }
        }
    }
    found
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
