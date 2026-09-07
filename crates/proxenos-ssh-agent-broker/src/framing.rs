// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-1 — the agent protocol's outer framing (draft-miller-ssh-agent §3):
//!
//! ```text
//! uint32              length
//! byte                type
//! byte[length - 1]    contents
//! ```
//!
//! [`FrameDecoder`] is one connection's inbound buffer. It judges every frame
//! header the moment its four bytes exist — before any of the body has to
//! arrive, and never by allocating what the header announces — so a peer that
//! claims four gigabytes is refused on the four bytes it actually sent. The
//! two header faults (a zero length, which leaves no room for the type byte,
//! and a length over [`MAX_FRAME_LEN`]) are connection-fatal: OpenSSH's agent
//! closes the socket on them (`process_message` returns -1) and so does the
//! driver that owns this decoder; the decoder itself stays dead and repeats
//! the fault on every later call, so no frame can slip past it. What is
//! *inside* a frame is a message concern and never reaches this module.
//!
//! Frames come out as [`Frame`]s whose bytes zeroize on drop. The type byte is
//! not consulted here, so a refused ADD_IDENTITY carrying a private key is
//! held exactly as long as its refusal takes (the workspace invariant that
//! inbound bytes carrying secret material are zeroized at the boundary), and
//! its bytes in the connection buffer are zeroed the moment it is handed out.
//! Compaction moves the live tail down and zeroes the positions it vacated
//! before shortening the buffer, so no stale image of a partial frame outlives
//! the compaction in the buffer's spare capacity. `Debug` on the decoder — and
//! so on the [`crate::connection::Connection`] and every pending that holds
//! one — prints lengths and the fault, never a byte: a `tracing::debug!(?step)`
//! in the daemon must not be the place a sandbox's key material reaches a
//! log. The known limit is the one every `Zeroizing<Vec<u8>>` shares: growing
//! the buffer may leave an earlier copy behind in freed memory.

use core::fmt;

use zeroize::{Zeroize, Zeroizing};

use crate::MAX_FRAME_LEN;

/// Why the decoder refused — or, for the last variant, why the connection
/// that owns it will not go on. The first two are judged from a header alone
/// and kill the connection; the third is only reported when the peer closes;
/// the fourth is never the decoder's, only [`crate::connection::Connection`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// A header announced `length = 0`, which leaves no room for a type byte.
    #[error("zero-length frame: no room for a type byte")]
    ZeroLength,
    /// A header announced more than the 256 KiB ceiling.
    #[error("frame of {len} byte(s) exceeds the 256 KiB ceiling")]
    OverCeiling {
        /// The announced `length`.
        len: u32,
    },
    /// The stream ended inside a frame.
    #[error("stream ended inside a frame: {have} of {need} byte(s) arrived")]
    Truncated {
        /// Bytes of the partial frame that did arrive.
        have: usize,
        /// Bytes the frame needed, header included — 4 when even the header
        /// was incomplete.
        need: usize,
    },
    /// An effect the connection yielded was dropped unresolved: the frame it
    /// stood for is consumed, the sandbox is owed a reply that can no longer
    /// land in request order, and the daemon a record that was never built.
    /// The connection is closing; nothing more is served on it.
    #[error("an in-flight effect was dropped unresolved; the connection is closing")]
    EffectAbandoned,
}

/// Why [`encode_frame`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    /// The type byte plus payload would exceed the ceiling.
    #[error("frame of {len} byte(s) would exceed the 256 KiB ceiling")]
    OverCeiling {
        /// The `length` the frame would have carried.
        len: usize,
    },
}

/// One complete frame: its type byte and the contents after it. The bytes
/// zeroize when the frame is dropped, and `Debug` prints neither.
pub struct Frame {
    /// Header, type byte and contents, exactly as received.
    bytes: Zeroizing<Vec<u8>>,
}

impl Frame {
    /// The message type byte.
    pub fn kind(&self) -> u8 {
        self.bytes[4]
    }

    /// The contents after the type byte.
    pub fn payload(&self) -> &[u8] {
        &self.bytes[5..]
    }

    /// The `length` the header carried: the type byte plus the contents.
    pub fn declared_len(&self) -> usize {
        self.bytes.len() - 4
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("kind", &self.kind())
            .field("payload_len", &self.payload().len())
            .finish()
    }
}

/// One connection's inbound framing state.
///
/// Consumed frames are copied out and their bytes in the buffer zeroed at
/// once; the dead prefix is compacted away on the next [`Self::push`], once
/// per read rather than once per frame, so a burst of tiny frames costs
/// linear time rather than a copy of the remainder per frame. `Debug` names
/// the lengths and the fault, never the bytes.
#[derive(Default)]
pub struct FrameDecoder {
    buf: Zeroizing<Vec<u8>>,
    /// Bytes at the front of `buf` already handed out as frames (and zeroed);
    /// dropped by the next `push`.
    consumed: usize,
    fatal: Option<FrameError>,
}

impl fmt::Debug for FrameDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameDecoder")
            .field("buffered", &self.buffered())
            .field("consumed", &self.consumed)
            .field("fatal", &self.fatal)
            .finish()
    }
}

impl FrameDecoder {
    /// An empty decoder for a fresh connection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Live bytes held: whatever complete frames [`Self::next_frame`] has not
    /// yet drained, plus at most one partial frame. After an eager drain this
    /// is below `MAX_FRAME_LEN + 4`, because anything larger would have been
    /// a complete frame.
    pub fn buffered(&self) -> usize {
        self.buf.len() - self.consumed
    }

    /// Append bytes read from the peer. A header fault at the front of the
    /// buffer is reported here as soon as its four bytes are present. After a
    /// fault nothing more is buffered: the connection is closing.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), FrameError> {
        self.check_fatal()?;
        self.compact();
        self.buf.extend_from_slice(bytes);
        self.front().map(|_| ())
    }

    /// Drop the dead prefix once per read: linear overall, and no threshold
    /// to tune. Not `Vec::drain`, which moves the live tail down and leaves
    /// its old image past the new length: the vacated positions are zeroed
    /// before the buffer is shortened, so a partial frame's bytes exist in
    /// exactly one place afterwards.
    fn compact(&mut self) {
        let live = self.buf.len() - self.consumed;
        self.buf.copy_within(self.consumed.., 0);
        self.buf[live..].zeroize();
        self.buf.truncate(live);
        self.consumed = 0;
    }

    /// The next complete frame, if one is buffered. Call until `Ok(None)`
    /// after every [`Self::push`]: the header of each following frame is
    /// judged only once it reaches the front.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        let Some(total) = self.front()? else {
            return Ok(None);
        };
        let start = self.consumed;
        let end = start + total;
        let frame = Frame {
            bytes: Zeroizing::new(self.buf[start..end].to_vec()),
        };
        // The frame now lives only in its own zeroizing allocation.
        self.buf[start..end].zeroize();
        self.consumed = end;
        Ok(Some(frame))
    }

    /// The peer closed. A partial frame left behind is reported as
    /// [`FrameError::Truncated`]; an empty buffer, or a complete frame the
    /// driver has yet to drain, is a clean close.
    pub fn finish(&mut self) -> Result<(), FrameError> {
        if self.front()?.is_some() || self.buffered() == 0 {
            return Ok(());
        }
        let have = self.buffered();
        let need = match self.live().get(..4) {
            Some(header) => 4 + declared(header),
            None => 4,
        };
        Err(FrameError::Truncated { have, need })
    }

    fn live(&self) -> &[u8] {
        &self.buf[self.consumed..]
    }

    fn check_fatal(&self) -> Result<(), FrameError> {
        self.fatal.map_or(Ok(()), Err)
    }

    /// Judge the header at the front of the live bytes. `Ok(Some(total))`: a
    /// complete frame of `total` bytes, header included, is buffered.
    /// `Ok(None)`: more bytes are needed. `Err`: a fatal header, now sticky.
    fn front(&mut self) -> Result<Option<usize>, FrameError> {
        self.check_fatal()?;
        let Some(header) = self.live().get(..4) else {
            return Ok(None);
        };
        let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
        let fault = if len == 0 {
            Some(FrameError::ZeroLength)
        } else if declared(header) > MAX_FRAME_LEN {
            Some(FrameError::OverCeiling { len })
        } else {
            None
        };
        if let Some(fault) = fault {
            self.fatal = Some(fault);
            return Err(fault);
        }
        let total = 4 + declared(header);
        Ok((self.buffered() >= total).then_some(total))
    }
}

/// The `length` word of a header, widened without a lossy cast.
fn declared(header: &[u8]) -> usize {
    let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    usize::try_from(len).unwrap_or(usize::MAX)
}

/// Frame a message for the wire: `uint32 length || type || payload`. Refuses
/// a payload the ceiling cannot carry — the same ceiling in both directions,
/// so a reply this broker builds is one an OpenSSH client will read.
pub fn encode_frame(kind: u8, payload: &[u8]) -> Result<Vec<u8>, EncodeError> {
    let len = payload.len() + 1;
    if len > MAX_FRAME_LEN {
        return Err(EncodeError::OverCeiling { len });
    }
    let word = u32::try_from(len).map_err(|_| EncodeError::OverCeiling { len })?;
    let mut out = Vec::with_capacity(4 + len);
    out.extend_from_slice(&word.to_be_bytes());
    out.push(kind);
    out.extend_from_slice(payload);
    Ok(out)
}

#[cfg(test)]
mod tests {
    //! The one place the private buffer can be read: the hand-out zeroize and
    //! the compaction are pinned here, where `buf` is visible. (The spare
    //! capacity `compact` zeroes before truncating cannot be read without
    //! `unsafe`, which this crate forbids; that clause is pinned by reading
    //! `compact`, not by a test.)

    use super::*;

    fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
        encode_frame(kind, payload).unwrap()
    }

    #[test]
    fn a_handed_out_frame_is_zeroed_in_the_buffer_at_once() {
        // An ADD_IDENTITY-shaped frame followed by a partial header: after the
        // hand-out the consumed region is all zero while the partial bytes are
        // untouched — before any push compacts anything.
        let mut dec = FrameDecoder::new();
        let mut wire = frame(17, &[0x41; 32]);
        wire.extend_from_slice(&[0, 0, 0]);
        dec.push(&wire).unwrap();
        let f = dec.next_frame().unwrap().expect("one frame");
        assert_eq!(f.kind(), 17);
        assert_eq!(f.payload(), &[0x41; 32]);
        assert_eq!(dec.consumed, wire.len() - 3);
        assert!(
            dec.buf[..dec.consumed].iter().all(|&b| b == 0),
            "the handed-out bytes still sit in the buffer"
        );
        assert_eq!(&dec.buf[dec.consumed..], &[0, 0, 0]);
        assert!(dec.next_frame().unwrap().is_none());
    }

    #[test]
    fn compaction_keeps_exactly_the_live_bytes_and_resets_consumed() {
        let mut dec = FrameDecoder::new();
        let sign = frame(13, &[0x11; 95]);
        let add = frame(17, &[0xAA; 150]);
        let mut first = sign.clone();
        first.extend_from_slice(&add[..100]);
        dec.push(&first).unwrap();
        assert_eq!(dec.next_frame().unwrap().expect("the sign").kind(), 13);
        assert!(dec.next_frame().unwrap().is_none());
        assert_eq!(dec.consumed, sign.len());
        // The next push compacts: the partial frame moves to the front, the
        // buffer holds nothing else, and the frame completes on later pushes.
        dec.push(&add[100..105]).unwrap();
        assert_eq!(dec.consumed, 0);
        assert_eq!(dec.buf.len(), 105);
        assert_eq!(&dec.buf[..], &add[..105]);
        dec.push(&add[105..]).unwrap();
        let f = dec.next_frame().unwrap().expect("the add");
        assert_eq!(f.kind(), 17);
        assert_eq!(f.payload(), &[0xAA; 150]);
        assert!(dec.buf[..dec.consumed].iter().all(|&b| b == 0));
    }

    #[test]
    fn debug_names_lengths_and_the_fault_never_the_bytes() {
        let mut dec = FrameDecoder::new();
        let mut wire = frame(11, &[]);
        let add = frame(17, b"PRIVATE-KEY-BYTES");
        wire.extend_from_slice(&add[..add.len() - 2]);
        dec.push(&wire).unwrap();
        let shown = format!("{dec:?}");
        assert_eq!(
            shown,
            format!(
                "FrameDecoder {{ buffered: {}, consumed: 0, fatal: None }}",
                wire.len()
            )
        );
        // A derived Debug would print the bytes as decimals.
        assert!(!shown.contains("80, 82, 73, 86"), "{shown}");
    }
}
