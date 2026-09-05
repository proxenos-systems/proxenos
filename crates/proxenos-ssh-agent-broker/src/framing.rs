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
//! The known limit is the one every `Zeroizing<Vec<u8>>` shares: growing the
//! buffer may leave an earlier copy behind in freed memory.

use core::fmt;

use zeroize::{Zeroize, Zeroizing};

use crate::MAX_FRAME_LEN;

/// Why the decoder refused. The first two are judged from a header alone and
/// kill the connection; the third is only reported when the peer closes.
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
/// linear time rather than a copy of the remainder per frame.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Zeroizing<Vec<u8>>,
    /// Bytes at the front of `buf` already handed out as frames (and zeroed);
    /// dropped by the next `push`.
    consumed: usize,
    fatal: Option<FrameError>,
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
        // Compact the dead prefix once per read: linear overall, and no
        // threshold to tune.
        self.buf.drain(..self.consumed);
        self.consumed = 0;
        self.buf.extend_from_slice(bytes);
        self.front().map(|_| ())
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
