// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The SSH wire encoding (RFC 4251 §5), exactly as far as the agent protocol
//! and its to-be-signed grammars use it: `byte`, `uint32`, `string`.
//!
//! Everything in this crate that reads attacker-supplied bytes reads them
//! through [`Reader`], so there is one place where a short field, an
//! over-long `string`, or bytes left over after the last field become a typed
//! refusal instead of a panic or a silent acceptance. `boolean` is deliberately
//! not a reader method: the two grammars that carry one disagree about what a
//! byte other than 0 or 1 means (userauth's `sig_follows` must be exactly 1;
//! session-bind's `is_forwarding` is "any nonzero", as OpenSSH reads it), so
//! each grammar reads the raw byte and decides.

/// Why a wire read refused. Every variant is a malformation of the bytes
/// themselves; what a malformed field *means* for a message is the caller's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    /// Fewer bytes remain than the next fixed-width field needs.
    #[error("truncated: the next field needs {needed} byte(s), {remaining} remain")]
    Truncated {
        /// The field's width.
        needed: usize,
        /// What was left.
        remaining: usize,
    },
    /// A `string` announced more bytes than remain.
    #[error("string of {len} byte(s) announced with {remaining} remaining")]
    StringOverrun {
        /// The announced length.
        len: u32,
        /// What was left after the length word.
        remaining: usize,
    },
    /// Bytes remain after the grammar's last field. Refused rather than
    /// ignored: trailing bytes inside a to-be-signed blob would be signed.
    #[error("{0} trailing byte(s) after the last field")]
    TrailingBytes(usize),
}

/// A cursor over one message's bytes.
#[derive(Debug)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// Start reading `buf` from its first byte.
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// Bytes not yet consumed.
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// One `byte`.
    pub fn read_u8(&mut self) -> Result<u8, WireError> {
        let byte = *self.buf.get(self.pos).ok_or(WireError::Truncated {
            needed: 1,
            remaining: 0,
        })?;
        self.pos += 1;
        Ok(byte)
    }

    /// One big-endian `uint32`.
    pub fn read_u32(&mut self) -> Result<u32, WireError> {
        let end = self.pos + 4;
        let word = self.buf.get(self.pos..end).ok_or(WireError::Truncated {
            needed: 4,
            remaining: self.remaining(),
        })?;
        self.pos = end;
        Ok(u32::from_be_bytes([word[0], word[1], word[2], word[3]]))
    }

    /// One `string`: a `uint32` length followed by that many bytes, returned
    /// as a slice of the input (no copy — the caller decides what the bytes
    /// are, and a private key inside a refused message is never duplicated).
    pub fn read_string(&mut self) -> Result<&'a [u8], WireError> {
        let len = self.read_u32()?;
        let remaining = self.remaining();
        let n = usize::try_from(len).unwrap_or(usize::MAX);
        if n > remaining {
            return Err(WireError::StringOverrun { len, remaining });
        }
        let bytes = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(bytes)
    }

    /// The grammar is complete: refuse anything left over.
    pub fn finish(self) -> Result<(), WireError> {
        match self.remaining() {
            0 => Ok(()),
            n => Err(WireError::TrailingBytes(n)),
        }
    }
}
