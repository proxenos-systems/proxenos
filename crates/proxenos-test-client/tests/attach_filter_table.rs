// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table cases for the `sandbox attach` output filter: what is dropped,
//! what passes byte-for-byte, and the parser edges an attacker would aim
//! at. The property twin is `attach_filter_proptest.rs`.

#[path = "../src/attach_filter.rs"]
mod attach_filter;

use attach_filter::OutputFilter;

fn filter(input: &[u8]) -> Vec<u8> {
    let mut f = OutputFilter::new();
    let mut out = Vec::new();
    f.push(input, &mut out);
    out
}

/// Every byte fed separately: the most hostile chunking.
fn filter_bytewise(input: &[u8]) -> Vec<u8> {
    let mut f = OutputFilter::new();
    let mut out = Vec::new();
    for b in input {
        f.push(std::slice::from_ref(b), &mut out);
    }
    out
}

const CASES: &[(&str, &[u8], &[u8])] = &[
    // ---- dropped ----
    (
        "OSC 52 clipboard write, BEL-terminated",
        b"a\x1b]52;c;ZWNobyBwd25lZA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 52, ST-terminated",
        b"a\x1b]52;c;ZWNobyBwd25lZA==\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "OSC 052: xterm's atoi reads 52",
        b"a\x1b]052;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 52 with many leading zeros",
        b"a\x1b]0000000052;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 52x: atoi stops at the first non-digit",
        b"a\x1b]52x;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 1337 iTerm2 file transfer",
        b"a\x1b]1337;File=name=eA==:eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 5522 kitty clipboard",
        b"a\x1b]5522;type=write\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "OSC 5113 kitty file transfer",
        b"a\x1b]5113;ac=send\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "OSC 9 notification",
        b"a\x1b]9;Update ready\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 99 kitty notification",
        b"a\x1b]99;;hi\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "OSC 777 notification",
        b"a\x1b]777;notify;t;b\x07b",
        b"a\x1b\\b",
    ),
    (
        "oversized selector fails closed (could alias under wrapping)",
        b"a\x1b]4294967348;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "OSC 52 aborted by ESC: the ESC starts a kept CSI",
        b"a\x1b]52;c;eA==\x1b[1mB",
        b"a\x1b\\\x1b[1mB",
    ),
    (
        "OSC 52 aborted by CAN",
        b"a\x1b]52;c;eA==\x18b",
        b"a\x1b\\b",
    ),
    (
        "OSC 52 aborted by SUB",
        b"a\x1b]52;c;eA==\x1ab",
        b"a\x1b\\b",
    ),
    (
        "tmux passthrough DCS carrying an OSC 52 (doubled ESC)",
        b"a\x1bPtmux;\x1b\x1b]52;c;eA==\x07\x1b\\b",
        // ST for the DCS; its doubled ESC ends it (as in the terminal) and
        // the inner OSC 52 is dropped in turn; the outer ST passes.
        b"a\x1b\\\x1b\x1b\\\x1b\\b",
    ),
    (
        "iTerm2 tmux -CC integration",
        b"a\x1bP1000p%begin\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "iTerm2 tmux -CC with a zero-padded parameter",
        b"a\x1bP01000p\x1b\\b",
        b"a\x1b\\b",
    ),
    // ---- C0 and DEL inside an escape, a selector, a DCS prefix (DEC model) ----
    (
        "LF inside an escape executes in place; the escape continues into OSC 52",
        b"a\x1b\n]52;c;cGF5bG9hZA==\x07b",
        b"a\n\x1b\\b",
    ),
    (
        "NUL inside an escape",
        b"a\x1b\x00]52;c;eA==\x07b",
        b"a\x00\x1b\\b",
    ),
    (
        "DEL inside an escape is ignored; the escape continues into OSC 52",
        b"a\x1b\x7f]52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "LF before the selector",
        b"a\x1b]\n52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "NUL inside the selector (5 NUL 2 is 52)",
        b"a\x1b]5\x002;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "CR inside the selector (133 CR 7 is 1337)",
        b"a\x1b]133\r7;File=name=eA==:eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "DEL inside the selector",
        b"a\x1b]5\x7f2;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "TAB before the selector is dropped like any C0, so this is 52",
        b"a\x1b]\t52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "NUL inside a DCS parameter (1 NUL 000 is 1000)",
        b"a\x1bP1\x00000p%begin\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "LF before a DCS final byte (tmux's wrapper)",
        b"a\x1bP\ntmux;\x1b\x1b]52;c;eA==\x07\x1b\\b",
        b"a\x1b\\\x1b\x1b\\\x1b\\b",
    ),
    (
        "LF inside the tmux wrapper's body prefix (dropped while matching)",
        b"a\x1bPt\nmux;x\x1b\\b",
        b"a\x1b\\b",
    ),
    // ---- SOS, PM, APC: dropped whole ----
    (
        "kitty graphics APC reading a host file by path (t=f)",
        b"a\x1b_Ga=T,f=100,t=f;L2V0Yy9wYXNzd2Q=\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "kitty graphics APC with direct image data",
        b"a\x1b_Ga=T,f=24,s=1,v=1;AAAA\x1b\\b",
        b"a\x1b\\b",
    ),
    ("PM string", b"a\x1b^payload\x1b\\b", b"a\x1b\\b"),
    ("SOS string", b"a\x1bXpayload\x1b\\b", b"a\x1b\\b"),
    ("APC aborted by CAN", b"a\x1b_Gxx\x18b", b"a\x1b\\b"),
    (
        "BEL does not end an APC (DEC model)",
        b"a\x1b_G\x07hidden\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "an APC body cannot hide an OSC 52: its ESC is judged afresh",
        b"a\x1b_G\x1b]52;c;eA==\x07b",
        b"a\x1b\\\x1b\\b",
    ),
    // ---- DCS parameters and intermediates before the final byte ----
    (
        "tmux wrapper behind a parameter (DCS 0 tmux;)",
        b"a\x1bP0tmux;\x1b\x1b]52;c;QUFB\x07\x1b\\b",
        b"a\x1b\\\x1b\x1b\\\x1b\\b",
    ),
    (
        "tmux wrapper behind parameters (DCS 52;tmux;)",
        b"a\x1bP52;tmux;AAA\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "tmux wrapper behind an intermediate (DCS SP tmux;)",
        b"a\x1bP tmux;AAA\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "tmux unescapes ESC x inside a DCS body: DCS tmux ESC ; fails closed",
        b"a\x1bPtmux\x1b;b",
        b"a\x1b\\\x1b;b",
    ),
    (
        "iTerm2 1000p behind ;",
        b"a\x1bP;1000p%begin\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "iTerm2 1000p behind 1;",
        b"a\x1bP1;1000p\x1b\\b",
        b"a\x1b\\b",
    ),
    ("iTerm2 1000p behind >", b"a\x1bP>1000p\x1b\\b", b"a\x1b\\b"),
    (
        "every p-final DCS goes (DECRSTS, collateral)",
        b"a\x1bP1$pdata\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "kitty remote control",
        b"a\x1bP@kitty-cmd{\"cmd\":\"launch\"}\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "kitty's DCS family behind a parameter",
        b"a\x1bP0@kitty-print|aGk=\x1b\\b",
        b"a\x1b\\b",
    ),
    (
        "a DCS parameter run past its bound fails closed",
        b"a\x1bP;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;q\x1b\\b",
        b"a\x1b\\b",
    ),
    // ---- non-ASCII inside an escape, a selector, a DCS prefix ----
    (
        "ESC then a UTF-8 character: vte stays in the escape, so it becomes ST",
        "a\x1bé]52;c;eA==\x07b".as_bytes(),
        b"a\x1b\\]52;c;eA==\x07b",
    ),
    (
        "a UTF-8 character inside the selector",
        "a\x1b]5é2;c;eA==\x07b".as_bytes(),
        b"a\x1b\\b",
    ),
    (
        "a UTF-8 character before a DCS final byte",
        "a\x1bPétmux;AAA\x1b\\b".as_bytes(),
        b"a\x1b\\b",
    ),
    // ---- the selector's first byte ----
    (
        "blank before the selector (atoi skips it)",
        b"a\x1b] 52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "sign before the selector",
        b"a\x1b]+52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "; before the selector",
        b"a\x1b];52;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    // ---- numeric bounds ----
    (
        "16 leading zeros then 52",
        b"a\x1b]000000000000000052;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "17 leading zeros fail closed",
        b"a\x1b]00000000000000000;t\x07b",
        b"a\x1b\\b",
    ),
    (
        "a 6-digit selector fails closed",
        b"a\x1b]100000;t\x07b",
        b"a\x1b\\b",
    ),
    (
        "65588 would alias 52 in a wrapping u16",
        b"a\x1b]65588;c;eA==\x07b",
        b"a\x1b\\b",
    ),
    (
        "65536 is past the u16 bound",
        b"a\x1b]65536;t\x07b",
        b"a\x1b\\b",
    ),
    (
        "8-bit OSC introducer at a lead position",
        b"a\x9d52;c;eA==\x07b",
        b"a52;c;eA==\x07b",
    ),
    ("8-bit DCS and ST at lead positions", b"a\x90x\x9cb", b"axb"),
    // ---- C1 in any encoding, and malformed UTF-8 ----
    (
        "UTF-8-encoded C1 OSC introducer (C2 9D) carrying a 52",
        b"a\xc2\x9d52;c;eA==\x07b",
        b"a52;c;eA==\x07b",
    ),
    (
        "UTF-8-encoded C1 DCS (C2 90) and ST (C2 9C)",
        b"a\xc2\x90x\xc2\x9cb",
        b"axb",
    ),
    ("overlong 3-byte C1 (E0 82 9D)", b"a\xe0\x82\x9db", b"ab"),
    (
        "overlong 4-byte C1 (F0 80 82 9D)",
        b"a\xf0\x80\x82\x9db",
        b"ab",
    ),
    (
        "overlong ESC (C0 9B) for a lenient decoder",
        b"a\xc0\x9b[31mb",
        b"a[31mb",
    ),
    ("overlong ']' (C1 9D)", b"a\xc1\x9db", b"ab"),
    ("UTF-16 surrogate (ED A0 80)", b"a\xed\xa0\x80b", b"ab"),
    ("past U+10FFFF (F4 90 80 80)", b"a\xf4\x90\x80\x80b", b"ab"),
    ("bytes that never lead (F5, FF)", b"a\xf5\xffb", b"ab"),
    ("a sequence interrupted by text", b"a\xe6\xbcb", b"ab"),
    (
        "a sequence interrupted by ESC: the ESC is judged afresh",
        b"a\xe6\xbc\x1b[1mb",
        b"a\x1b[1mb",
    ),
    (
        "NBSP (C2 A0), the first code point past C1",
        b"a\xc2\xa0b",
        b"a\xc2\xa0b",
    ),
    (
        "s-circumflex (C5 9D): 0x9D as a continuation byte",
        b"a\xc5\x9db",
        b"a\xc5\x9db",
    ),
    // ---- passed byte-for-byte ----
    ("plain ASCII", b"hello, world\r\n", b"hello, world\r\n"),
    (
        "UTF-8 whose continuation bytes are 0x80..=0x9F",
        "ŝ é 漢 🦀".as_bytes(),
        "ŝ é 漢 🦀".as_bytes(),
    ),
    (
        "OSC 0 title",
        b"\x1b]0;my title\x07x",
        b"\x1b]0;my title\x07x",
    ),
    (
        "OSC 8 hyperlink",
        b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\",
        b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\",
    ),
    (
        "OSC 133 prompt mark (not 1337)",
        b"\x1b]133;A\x07$ ",
        b"\x1b]133;A\x07$ ",
    ),
    ("OSC 10 color query", b"\x1b]10;?\x07", b"\x1b]10;?\x07"),
    ("OSC with no selector", b"\x1b]L\x07", b"\x1b]L\x07"),
    (
        "CSI color and cursor",
        b"\x1b[31mred\x1b[0m\x1b[2J",
        b"\x1b[31mred\x1b[0m\x1b[2J",
    ),
    (
        "other DCS (sixel-ish)",
        b"\x1bPq#0;2;0;0;0\x1b\\",
        b"\x1bPq#0;2;0;0;0\x1b\\",
    ),
    ("DECRQSS query", b"\x1bP$qm\x1b\\", b"\x1bP$qm\x1b\\"),
    (
        "16 leading zeros then ; is OSC 0, kept",
        b"\x1b]0000000000000000;t\x07",
        b"\x1b]0000000000000000;t\x07",
    ),
    (
        "65535 is the largest kept selector",
        b"\x1b]65535;t\x07",
        b"\x1b]65535;t\x07",
    ),
    ("520 is not 52", b"\x1b]520;t\x07", b"\x1b]520;t\x07"),
    (
        "kitty color stack (OSC 30001)",
        b"\x1b]30001\x1b\\",
        b"\x1b]30001\x1b\\",
    ),
    (
        "Linux console palette (OSC P, a letter)",
        b"\x1b]P0ffffff",
        b"\x1b]P0ffffff",
    ),
    (
        "a C0 inside a kept selector is dropped",
        b"\x1b]0\n;title\x07",
        b"\x1b]0;title\x07",
    ),
    (
        "UTF-8 in a kept OSC body",
        "\x1b]0;é 漢\x07".as_bytes(),
        "\x1b]0;é 漢\x07".as_bytes(),
    ),
    (
        "a C0 inside an escape is written ahead of the held ESC",
        b"\x1b\r[1mB",
        b"\r\x1b[1mB",
    ),
    (
        "DEL inside an escape is dropped",
        b"\x1b\x7f[1mB",
        b"\x1b[1mB",
    ),
    ("ESC CAN passes", b"a\x1b\x18b", b"a\x1b\x18b"),
    (
        "BEL before a DCS final byte is dropped",
        b"\x1bP\x07q#0\x1b\\",
        b"\x1bPq#0\x1b\\",
    ),
    (
        "a DCS ended by ESC before its final byte",
        b"\x1bP1\x1b[1m",
        b"\x1bP1\x1b[1m",
    ),
    (
        "a t-final DCS that is not tmux's (DECRSPS)",
        b"\x1bP1$t1;1;1\x1b\\",
        b"\x1bP1$t1;1;1\x1b\\",
    ),
    ("XTGETTCAP (+q)", b"\x1bP+q544e\x1b\\", b"\x1bP+q544e\x1b\\"),
    (
        "a DCS parameter run at its bound is kept",
        b"\x1bP;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;q\x1b\\",
        b"\x1bP;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;q\x1b\\",
    ),
    (
        "UTF-8 in a kept DCS body",
        "\x1bPqé\x1b\\".as_bytes(),
        "\x1bPqé\x1b\\".as_bytes(),
    ),
    (
        "a lone trailing ESC is held, not written",
        b"abc\x1b",
        b"abc",
    ),
    // ---- the evasion the design guards: a KEPT string cannot hide an ESC ----
    (
        "kept DCS whose ESC ESC would end it in the terminal and start an OSC 52",
        b"\x1bPq\x1b\x1b]52;c;eA==\x07z",
        b"\x1bPq\x1b\x1b\\z",
    ),
    (
        "kept OSC 0 whose body hides an OSC 52 after an ESC",
        b"\x1b]0;t\x1b]52;c;eA==\x07z",
        // The ST that replaces the drop still ends the title where the
        // original ESC did, so "z" is text, not title.
        b"\x1b]0;t\x1b\\z",
    ),
];

#[test]
fn table() {
    for (name, input, want) in CASES {
        let got = filter(input);
        assert_eq!(
            got,
            *want,
            "{name}: got {:?}, want {:?}",
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(want)
        );
        let bytewise = filter_bytewise(input);
        assert_eq!(
            bytewise, *want,
            "{name}: byte-at-a-time chunking changed the result"
        );
    }
}

#[test]
fn a_utf8_c1_split_across_chunks_is_still_dropped() {
    let mut f = OutputFilter::new();
    let mut out = Vec::new();
    f.push(b"a\xc2", &mut out);
    f.push(b"\x9d52;c;eA==\x07b", &mut out);
    assert_eq!(out, b"a52;c;eA==\x07b");
    assert!(!out.windows(2).any(|w| w == b"\xc2\x9d"));
}

#[test]
fn a_dropped_payload_is_not_buffered() {
    // A 1 MiB OSC 52 body streamed through: the filter must neither emit it
    // nor hold it (bounded memory is a property of the states, so the proof
    // here is behavioural: the text after it still arrives).
    let mut f = OutputFilter::new();
    let mut out = Vec::new();
    f.push(b"\x1b]52;c;", &mut out);
    let chunk = vec![b'A'; 64 * 1024];
    for _ in 0..16 {
        f.push(&chunk, &mut out);
    }
    f.push(b"\x07after", &mut out);
    assert_eq!(out, b"\x1b\\after");
}
