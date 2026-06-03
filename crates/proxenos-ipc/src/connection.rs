// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! A bidirectional, length-delimited prost frame transport over a
//! stream socket.
//!
//! `Connection` is intentionally generic over the prost message type so
//! the daemon and test client can share one type. The daemon calls
//! `recv::<ClientFrame>` and `send::<&ServerFrame>`; the client mirrors
//! them.
//!
//! ## Transport-agnostic since 4.5b
//!
//! The inner stream is a trait object
//! (`Box<dyn AsyncReadWriteUnpin>`); UDS connections (production
//! client + daemon-on-Linux) and vsock connections (daemon-on-macOS
//! AVF guests) both produce the same `Connection` type. The codec
//! itself was already transport-agnostic; the trait-object boxing
//! generalizes the storage. One heap allocation per Connection at
//! construction; negligible.

use crate::codec::{MAX_FRAME_BYTES, build_codec};
use crate::error::IpcError;
use crate::peer::{self, PeerInfo};

use bytes::BytesMut;
use futures_util::{SinkExt, StreamExt};
use std::io;
use std::path::Path;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UnixStream;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

/// Marker trait combining the `AsyncRead + AsyncWrite + Unpin + Send`
/// bounds the Connection's stream needs. Auto-implemented for any type
/// satisfying those bounds; lets `Connection` hold its inner stream as
/// a single trait object regardless of transport (UDS today, vsock
/// from 4.5b, hypothetical TLS or QUIC later).
pub trait AsyncReadWriteUnpin: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T> AsyncReadWriteUnpin for T where T: AsyncRead + AsyncWrite + Unpin + Send {}

/// A length-delimited prost transport over an arbitrary stream socket.
pub struct Connection {
    framed: Framed<Box<dyn AsyncReadWriteUnpin>, LengthDelimitedCodec>,
    peer: PeerInfo,
}

impl Connection {
    /// Connect to a daemon listening at the Unix-socket `path`. The
    /// peer credentials of the daemon (server side) are read into
    /// [`PeerInfo`]; the client does not itself verify them — that's
    /// an application-level decision.
    pub async fn connect(path: &Path) -> Result<Self, IpcError> {
        let stream = UnixStream::connect(path).await?;
        let peer = peer::read_peer_info(&stream)?;
        Ok(Self::from_parts(stream, peer))
    }

    /// Connect to a daemon listening on vsock at `(cid, port)` (4.5b).
    ///
    /// Used by sandbox-internal entrypoints inside AVF VMs (and by
    /// integration tests). Vsock has no peer-credential mechanism;
    /// the resulting [`PeerInfo`] sets `uid: 0`, `pid: None`,
    /// `cid: Some(cid)` — daemon-side authorization runs through the
    /// `SandboxControlHello` nonce check rather than peer-cred match.
    pub async fn connect_vsock(cid: u32, port: u32) -> Result<Self, IpcError> {
        let stream = crate::vsock::AsyncVsockStream::connect(cid, port)?;
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(cid),
        };
        Ok(Self::from_parts(stream, peer))
    }

    /// Adopt an already-open vsock file descriptor produced by a
    /// per-VM listener (e.g., `arcbox-vz`'s `VirtioSocketConnection`)
    /// and wrap it as a `Connection`. Takes ownership of `fd` —
    /// the underlying socket closes when the returned connection
    /// is dropped (4.5c).
    ///
    /// `peer_cid` is recorded in [`PeerInfo::cid`] and is what the
    /// macOS backend's `accept_control_handshake` consults for the
    /// peer-CID attribution check.
    ///
    /// # Safety
    ///
    /// The caller MUST guarantee that `fd` is a valid, owned vsock
    /// stream fd and that no other code holds it. Violating either
    /// condition leaks fds or causes a double-close.
    pub unsafe fn from_owned_vsock_fd(
        fd: std::os::fd::RawFd,
        peer_cid: u32,
    ) -> Result<Self, IpcError> {
        // SAFETY: forwarded — the caller's contract covers it.
        let stream = unsafe { crate::vsock::AsyncVsockStream::from_owned_raw_fd(fd)? };
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(peer_cid),
        };
        Ok(Self::from_parts(stream, peer))
    }

    /// Wrap a server-side Unix stream accepted from a per-sandbox
    /// control-channel listener — the Linux analogue of
    /// [`Self::from_owned_vsock_fd`] (4.5c). Reads the connecting
    /// peer's `SO_PEERCRED` into [`PeerInfo`]; `pid` is what the
    /// backend's `accept_control_handshake` consults for its
    /// peer-PID attribution check.
    ///
    /// Unlike the daemon's shared [`crate::Listener`], this performs
    /// **no** UID verification: a per-sandbox listener's origin is
    /// structural (only the owning sandbox's bind-mount can reach the
    /// socket — ADR 0007), and the handshake is authorized by the
    /// `SandboxControlHello` nonce, not by peer UID.
    pub fn from_uds_server(stream: UnixStream) -> Result<Self, IpcError> {
        let peer = peer::read_peer_info(&stream)?;
        Ok(Self::from_parts(stream, peer))
    }

    pub(crate) fn from_parts<S: AsyncReadWriteUnpin + 'static>(stream: S, peer: PeerInfo) -> Self {
        let boxed: Box<dyn AsyncReadWriteUnpin> = Box::new(stream);
        Self {
            framed: Framed::new(boxed, build_codec()),
            peer,
        }
    }

    /// The verified peer credentials for this connection.
    pub fn peer(&self) -> &PeerInfo {
        &self.peer
    }

    /// Send a prost message as a 4-byte BE length-prefixed frame.
    ///
    /// Returns `FrameTooLarge` rather than truncating if the encoded message
    /// exceeds [`MAX_FRAME_BYTES`].
    pub async fn send<M: prost::Message>(&mut self, msg: &M) -> Result<(), IpcError> {
        let len = msg.encoded_len();
        if len > MAX_FRAME_BYTES {
            return Err(IpcError::FrameTooLarge {
                size: len,
                max: MAX_FRAME_BYTES,
            });
        }
        let mut buf = BytesMut::with_capacity(len);
        msg.encode(&mut buf)?;
        self.framed.send(buf.freeze()).await?;
        Ok(())
    }

    /// Receive the next prost message. Returns `Ok(None)` on clean EOF.
    pub async fn recv<M: prost::Message + Default>(&mut self) -> Result<Option<M>, IpcError> {
        match self.framed.next().await {
            None => Ok(None),
            Some(Ok(bytes)) => Ok(Some(M::decode(bytes)?)),
            Some(Err(e)) => Err(map_decode_error(e)),
        }
    }
}

fn map_decode_error(e: io::Error) -> IpcError {
    // LengthDelimitedCodec rejects oversized lengths with InvalidData.
    if e.kind() == io::ErrorKind::InvalidData {
        let msg = e.to_string().to_lowercase();
        if msg.contains("max") || msg.contains("frame") {
            return IpcError::FrameTooLarge {
                size: 0,
                max: MAX_FRAME_BYTES,
            };
        }
    }
    if e.kind() == io::ErrorKind::UnexpectedEof {
        return IpcError::PeerClosed;
    }
    IpcError::Io(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use proxenos_proto::ipc::PingResponse;

    #[test]
    fn encoded_len_under_max_is_accepted_at_compute() {
        let msg = PingResponse {
            daemon_version: "0.0.1".into(),
        };
        assert!(msg.encoded_len() < MAX_FRAME_BYTES);
    }
}
