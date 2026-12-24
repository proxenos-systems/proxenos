// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What proxd keeps of one exec's captured output: at most a budget, for
//! stdout and stderr together.
//!
//! Over the budget the LONGER stream loses its oldest bytes, so the end of
//! each stream stays and a stream of up to half the budget is always whole: a
//! flood on stdout cannot push out the error that stderr printed before it.
//! What is left out is counted, never silent.
//!
//! The budget counts kept bytes. The memory behind them can be a few times as
//! much, and is bounded too: a ring grows in steps and gives nothing back.

use std::collections::VecDeque;

/// Which of an exec's two output streams a piece belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputStream {
    /// The command's stdout.
    Stdout,
    /// The command's stderr.
    Stderr,
}

/// One stream's kept bytes and the count of those left out before them.
/// Bytes in a ring, not a list of the pieces that arrived: a guest may send
/// one-byte pieces, and a list of those costs many times their bytes.
#[derive(Debug, Default)]
struct Ring {
    bytes: VecDeque<u8>,
    left_out: u64,
}

impl Ring {
    fn drop_oldest(&mut self, count: usize) {
        self.bytes.drain(..count);
        self.left_out += count as u64;
    }
}

/// The two streams of one exec, never more than `budget` bytes together.
#[derive(Debug)]
pub struct KeptOutput {
    budget: usize,
    stdout: Ring,
    stderr: Ring,
}

/// What [`KeptOutput::finish`] hands over.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FinishedOutput {
    /// The end of stdout.
    pub stdout: Vec<u8>,
    /// Bytes of stdout left out before it.
    pub stdout_left_out: u64,
    /// The end of stderr.
    pub stderr: Vec<u8>,
    /// Bytes of stderr left out before it.
    pub stderr_left_out: u64,
}

impl KeptOutput {
    /// An empty buffer for `budget` bytes. Nothing is reserved up front.
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            stdout: Ring::default(),
            stderr: Ring::default(),
        }
    }

    /// Append `piece` to `stream`. Room is made first, so the buffer keeps at
    /// most the budget at every moment.
    pub fn push(&mut self, stream: OutputStream, piece: &[u8]) {
        let half = self.budget / 2;
        let (own, own_share, other) = match stream {
            OutputStream::Stdout => (&mut self.stdout, half, &mut self.stderr),
            OutputStream::Stderr => (&mut self.stderr, self.budget - half, &mut self.stdout),
        };
        let own_len = own.bytes.len() + piece.len();
        let other_len = other.bytes.len();
        // Each stream may have its half, and what the other one does not use.
        let own_max = own_share.max(self.budget.saturating_sub(other_len));
        let other_max = (self.budget - own_share).max(self.budget.saturating_sub(own_len));
        other.drop_oldest(other_len.saturating_sub(other_max));
        // The oldest bytes are those already kept, then the piece's own start.
        let over = own_len.saturating_sub(own_max);
        let from_kept = over.min(own.bytes.len());
        own.drop_oldest(from_kept);
        let from_piece = over - from_kept;
        own.left_out += from_piece as u64;
        own.bytes.extend(&piece[from_piece..]);
    }

    /// The kept end of each stream, and how much is missing before it.
    pub fn finish(self) -> FinishedOutput {
        FinishedOutput {
            stdout: self.stdout.bytes.into(),
            stdout_left_out: self.stdout.left_out,
            stderr: self.stderr.bytes.into(),
            stderr_left_out: self.stderr.left_out,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::OutputStream::{Stderr, Stdout};
    use super::*;

    fn kept(budget: usize, pieces: &[(OutputStream, &str)]) -> (String, u64, String, u64) {
        let mut output = KeptOutput::new(budget);
        for (stream, piece) in pieces {
            output.push(*stream, piece.as_bytes());
            assert!(output.stdout.bytes.len() + output.stderr.bytes.len() <= budget);
        }
        let done = output.finish();
        (
            String::from_utf8(done.stdout).unwrap(),
            done.stdout_left_out,
            String::from_utf8(done.stderr).unwrap(),
            done.stderr_left_out,
        )
    }

    /// Budget 10: which stream gives way, and how much of it.
    #[test]
    fn the_longer_stream_gives_way_table() {
        type Case<'a> = (
            &'a str,
            &'a [(OutputStream, &'a str)],
            (&'a str, u64, &'a str, u64),
        );
        let cases: &[Case] = &[
            ("nothing", &[], ("", 0, "", 0)),
            (
                "exactly the budget",
                &[(Stdout, "abcdef"), (Stderr, "wxyz")],
                ("abcdef", 0, "wxyz", 0),
            ),
            (
                "one stream alone keeps its end",
                &[(Stdout, "abcdefgh"), (Stdout, "ijklm")],
                ("defghijklm", 3, "", 0),
            ),
            (
                "one piece over the budget",
                &[(Stderr, "abcdefghijklm")],
                ("", 0, "defghijklm", 3),
            ),
            (
                "a flood on stdout leaves an earlier error whole",
                &[(Stderr, "err"), (Stdout, "abcdefghij"), (Stdout, "klm")],
                ("ghijklm", 6, "err", 0),
            ),
            (
                "a late error makes the longer stream give way",
                &[(Stdout, "abcdefghij"), (Stderr, "err")],
                ("defghij", 3, "err", 0),
            ),
            (
                "both over their half",
                &[(Stdout, "abcdefgh"), (Stderr, "stuvwxyz")],
                ("defgh", 3, "vwxyz", 3),
            ),
        ];
        for (name, pieces, want) in cases {
            let (stdout, stdout_out, stderr, stderr_out) = kept(10, pieces);
            assert_eq!(
                (stdout.as_str(), stdout_out, stderr.as_str(), stderr_out),
                *want,
                "{name}"
            );
        }
    }
}
