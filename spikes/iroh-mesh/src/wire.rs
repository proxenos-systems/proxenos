// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! H5 — proxd's frame model, riding an arbitrary stream.
//!
//! `build_codec` + `MAX_FRAME_BYTES` are **vendored verbatim** from
//! `crates/proxenos-ipc/src/codec.rs` @ 15a6403, and `FramedConn` reproduces
//! `crates/proxenos-ipc/src/connection.rs`'s `from_parts`/`send`/`recv` over the
//! same `Box<dyn AsyncReadWriteUnpin>` boxing (@ 15a6403). Keep in sync by hand.
//! Testing THIS exact codec over an iroh bi-stream is the substance of H5.

use std::fmt;

use bytes::BytesMut;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LengthDelimitedCodec};

/// Maximum frame body size in bytes (vendored, normative). Frames whose length
/// prefix exceeds this are rejected at decode time before any body is read.
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Vendored verbatim from `proxenos-ipc`: 4-byte big-endian length prefix, 16 MiB cap.
pub fn build_codec() -> LengthDelimitedCodec {
    LengthDelimitedCodec::builder()
        .length_field_length(4)
        .big_endian()
        .max_frame_length(MAX_FRAME_BYTES)
        .new_codec()
}

/// Marker trait combining the bounds `FramedConn`'s stream needs. Auto-implemented
/// for any type satisfying them — an iroh `tokio::io::Join<RecvStream, SendStream>`
/// does, which is the whole point of H5.
pub trait AsyncReadWriteUnpin: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T> AsyncReadWriteUnpin for T where T: AsyncRead + AsyncWrite + Unpin + Send {}

/// Wire-layer error. `FrameTooLarge` is distinguished so H5 can assert the same
/// `MAX_FRAME_BYTES` semantics proxd enforces.
#[derive(Debug)]
pub enum WireError {
    FrameTooLarge { size: usize, max: usize },
    Io(std::io::Error),
    Decode(prost::DecodeError),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::FrameTooLarge { size, max } => {
                write!(f, "frame too large: {size} > {max}")
            }
            WireError::Io(e) => write!(f, "io: {e}"),
            WireError::Decode(e) => write!(f, "decode: {e}"),
        }
    }
}
impl std::error::Error for WireError {}

impl WireError {
    pub fn is_frame_too_large(&self) -> bool {
        matches!(self, WireError::FrameTooLarge { .. })
    }
}

/// A length-delimited prost transport over any `AsyncReadWriteUnpin` stream —
/// the vendored `Connection`, minus the daemon's `PeerInfo` (mesh attribution is
/// the peer's TLS-verified `EndpointId`, tracked by the caller).
pub struct FramedConn {
    framed: Framed<Box<dyn AsyncReadWriteUnpin>, LengthDelimitedCodec>,
}

impl FramedConn {
    /// The `from_parts` choke point: box any stream and frame it. An iroh
    /// `tokio::io::join(recv, send)` enters here.
    pub fn from_stream<S: AsyncReadWriteUnpin + 'static>(stream: S) -> Self {
        let boxed: Box<dyn AsyncReadWriteUnpin> = Box::new(stream);
        Self {
            framed: Framed::new(boxed, build_codec()),
        }
    }

    /// Send a prost message as a 4-byte BE length-prefixed frame. Returns
    /// `FrameTooLarge` rather than truncating when the encoded length exceeds
    /// `MAX_FRAME_BYTES` (verbatim proxd semantics).
    pub async fn send<M: prost::Message>(&mut self, msg: &M) -> Result<(), WireError> {
        let len = msg.encoded_len();
        if len > MAX_FRAME_BYTES {
            return Err(WireError::FrameTooLarge {
                size: len,
                max: MAX_FRAME_BYTES,
            });
        }
        let mut buf = BytesMut::with_capacity(len);
        msg.encode(&mut buf)
            .map_err(|e| WireError::Io(std::io::Error::other(e.to_string())))?;
        self.framed
            .send(buf.freeze())
            .await
            .map_err(WireError::Io)?;
        Ok(())
    }

    /// Receive the next prost message. `Ok(None)` on clean EOF.
    pub async fn recv<M: prost::Message + Default>(&mut self) -> Result<Option<M>, WireError> {
        match self.framed.next().await {
            None => Ok(None),
            Some(Ok(bytes)) => Ok(Some(M::decode(bytes).map_err(WireError::Decode)?)),
            Some(Err(e)) => Err(WireError::Io(e)),
        }
    }
}

/// Spike-local frame — any `prost::Message` drives the identical encode/decode
/// path, so this keeps the base H5 test hermetic. `kind`: 0=ping 1=echo 2=bulk.
#[derive(Clone, PartialEq, prost::Message)]
pub struct EchoFrame {
    #[prost(uint32, tag = "1")]
    pub kind: u32,
    #[prost(uint64, tag = "2")]
    pub seq: u64,
    #[prost(bytes = "vec", tag = "3")]
    pub payload: Vec<u8>,
}
