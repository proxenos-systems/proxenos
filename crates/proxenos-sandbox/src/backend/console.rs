// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A VM guest's console, and its VMM's output, as lines for proxd's log.
//!
//! The bytes are the guest's to choose, so a line is bounded, and no byte ends
//! the reading: a line over [`MAX_LINE_BYTES`] is left out whole with a notice,
//! and so is one that is not UTF-8, because [`loggable`] could miss a token with
//! a bad byte in it (owed/release-readiness/t9/174). Finding the lines, the bound
//! and the skipping are tokio-util's. The codec is fed by hand because `FramedRead`
//! ends its stream after an error.

use tokio_util::bytes::BytesMut;
use tokio_util::codec::{AnyDelimiterCodec, Decoder};

use super::cmdline::loggable;

/// The longest line that is logged, without its newline. The longest known one
/// is the VMM's print of the request with the kernel command line, about 2 KiB.
const MAX_LINE_BYTES: usize = 16 * 1024;

/// What proxd logs in place of a longer line.
const TOO_LONG: &str = "(a console line over 16 KiB was left out)";

/// What proxd logs in place of a line that is not UTF-8.
const NOT_UTF8: &str = "(a console line that is not UTF-8 was left out)";

/// How much a reader takes from a console at a time.
pub(crate) const PIECE_BYTES: usize = 4096;

/// One console's bytes, cut into the lines proxd may log.
pub(crate) struct ConsoleLines {
    codec: AnyDelimiterCodec,
    buf: BytesMut,
}

impl ConsoleLines {
    pub(crate) fn new() -> Self {
        Self {
            // The second argument is for encoding, which nothing here does.
            codec: AnyDelimiterCodec::new_with_max_length(
                b"\n".to_vec(),
                Vec::new(),
                MAX_LINE_BYTES,
            ),
            buf: BytesMut::new(),
        }
    }

    /// Take the next `bytes` and hand each line they finish to `log`; once the
    /// console has `ended`, an unfinished last line too.
    pub(crate) fn feed(&mut self, bytes: &[u8], ended: bool, mut log: impl FnMut(&str)) {
        self.buf.extend_from_slice(bytes);
        loop {
            let next = if ended {
                self.codec.decode_eof(&mut self.buf)
            } else {
                self.codec.decode(&mut self.buf)
            };
            match next {
                Ok(Some(line)) => match std::str::from_utf8(&line) {
                    // The carriage returns go first: one inside a token would
                    // hide it from `loggable`.
                    Ok(text) => log(loggable(&text.replace('\r', ""))),
                    Err(_) => log(NOT_UTF8),
                },
                Ok(None) => return,
                // The codec drops the rest of that line by itself.
                Err(_) => log(TOO_LONG),
            }
        }
    }
}

/// Hand each line of `console` to `log` until it ends or fails, which is how a
/// pipe looks once its VM is gone.
#[cfg(any(target_os = "macos", windows, test))]
pub(crate) fn read_console(mut console: impl std::io::Read, mut log: impl FnMut(&str)) {
    let mut lines = ConsoleLines::new();
    let mut piece = [0u8; PIECE_BYTES];
    loop {
        match console.read(&mut piece) {
            Ok(n) if n > 0 => lines.feed(&piece[..n], false, &mut log),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => break,
        }
    }
    lines.feed(&[], true, log);
}

#[cfg(test)]
mod tests {
    use super::super::cmdline::console_rig::{PLAIN_LINE, START_LINE};
    use super::*;
    use std::io;

    /// What is logged of a console that brings `pieces` and then ends.
    fn logged(pieces: &[&[u8]]) -> Vec<String> {
        let mut lines = ConsoleLines::new();
        let mut log = Vec::new();
        for piece in pieces {
            lines.feed(piece, false, |line| log.push(line.to_owned()));
        }
        lines.feed(&[], true, |line| log.push(line.to_owned()));
        log
    }

    /// A console that sends 1 MiB without a newline costs a bounded buffer, up to
    /// the notice and after it, and one notice.
    #[test]
    fn a_console_without_a_newline_costs_a_bounded_buffer() {
        let mut lines = ConsoleLines::new();
        let mut log = Vec::new();
        for sent in 1..=256 {
            lines.feed(&[b'x'; PIECE_BYTES], false, |line| {
                log.push(line.to_owned())
            });
            let (len, capacity) = (lines.buf.len(), lines.buf.capacity());
            assert!(len <= MAX_LINE_BYTES, "piece {sent}: {len} bytes held");
            assert!(
                capacity <= 2 * MAX_LINE_BYTES,
                "piece {sent}: room for {capacity} bytes"
            );
        }
        assert_eq!(log, [TOO_LONG]);
    }

    /// Only the long line is left out, finished or not. The limit counts a
    /// carriage return before the newline.
    #[test]
    fn a_line_over_the_limit_is_left_out_alone() {
        let longest = "x".repeat(MAX_LINE_BYTES);
        let shown = |console: String| logged(&[console.as_bytes()]);
        assert_eq!(shown(format!("{longest}\nnext\n")), [&longest, "next"]);
        assert_eq!(shown(format!("{longest}x\nnext\n")), [TOO_LONG, "next"]);
        assert_eq!(shown(format!("{longest}\r\nnext\n")), [TOO_LONG, "next"]);
        assert_eq!(
            shown(format!("first\n{longest}{longest}{longest}")),
            ["first", TOO_LONG]
        );
    }

    /// A line with a byte that is not UTF-8 is left out, and the reading goes on.
    #[test]
    fn a_line_that_is_not_utf8_is_left_out_alone() {
        assert_eq!(logged(&[b"one \xff byte\nnext\n"]), [NOT_UTF8, "next"]);
    }

    /// owed/release-readiness/t9/172's rule holds for a start line in any of these
    /// shapes: only a notice is logged.
    #[test]
    fn a_start_line_in_any_shape_leaves_only_a_notice() {
        let left_out = loggable(START_LINE);
        assert_ne!(left_out, START_LINE);
        let with = |token: &[u8]| {
            let between: Vec<&[u8]> = START_LINE.split("proxenos.").map(str::as_bytes).collect();
            between.join(token)
        };
        let cases: [(&str, Vec<u8>, &str); 6] = [
            ("plain", START_LINE.into(), left_out),
            (
                "with a bad byte inside each token",
                with(b"proxenos\xff."),
                NOT_UTF8,
            ),
            (
                "with a bad byte for a letter of each token",
                with(b"pr\xffxenos."),
                NOT_UTF8,
            ),
            (
                "with a bad byte after the values",
                [START_LINE.as_bytes(), b" \xff"].concat(),
                NOT_UTF8,
            ),
            (
                "with a carriage return in each token",
                with(b"proxenos\r."),
                left_out,
            ),
            (
                "over the limit",
                format!("{START_LINE}{}", "x".repeat(MAX_LINE_BYTES)).into(),
                TOO_LONG,
            ),
        ];
        for (shape, line, notice) in cases {
            assert_eq!(logged(&[&line, b"\n"]), [notice], "{shape}, finished");
            assert_eq!(logged(&[&line]), [notice], "{shape}, unfinished");
        }
    }

    /// Where a read ends changes nothing, and an unfinished last line is logged.
    #[test]
    fn any_cut_reads_the_same() {
        let console = "one\r\n\nthr\u{e9}e\nlast".as_bytes();
        for cut in 0..=console.len() {
            let (before, after) = console.split_at(cut);
            assert_eq!(
                logged(&[before, after]),
                ["one", "", "thr\u{e9}e", "last"],
                "cut at {cut}"
            );
        }
    }

    /// An interrupted read is tried again. Any other failure is the end, and what
    /// came before it is logged.
    #[test]
    fn read_console_goes_on_after_an_interrupted_read() {
        struct Reads(Vec<io::Result<&'static str>>);
        impl io::Read for Reads {
            fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
                let bytes = self.0.remove(0)?.as_bytes();
                into[..bytes.len()].copy_from_slice(bytes);
                Ok(bytes.len())
            }
        }
        let mut log = Vec::new();
        read_console(
            Reads(vec![
                Ok("one\ntw"),
                Err(io::ErrorKind::Interrupted.into()),
                Ok("o\n"),
                Ok(PLAIN_LINE),
                Err(io::ErrorKind::BrokenPipe.into()),
            ]),
            |line| log.push(line.to_owned()),
        );
        assert_eq!(log, ["one", "two", PLAIN_LINE]);
    }
}
