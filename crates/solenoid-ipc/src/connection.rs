//! A bidirectional, length-delimited prost frame transport over a Unix socket.
//!
//! `Connection` is intentionally generic over the prost message type so the
//! daemon and test client can share one type. The daemon calls
//! `recv::<ClientFrame>` and `send::<&ServerFrame>`; the client mirrors them.

use crate::codec::{MAX_FRAME_BYTES, build_codec};
use crate::error::IpcError;
use crate::peer::{self, PeerInfo};

use bytes::BytesMut;
use futures_util::{SinkExt, StreamExt};
use std::io;
use std::path::Path;
use tokio::net::UnixStream;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

/// A length-delimited prost transport over a Unix-domain stream socket.
pub struct Connection {
    framed: Framed<UnixStream, LengthDelimitedCodec>,
    peer: PeerInfo,
}

impl Connection {
    /// Connect to a daemon listening at `path`. The peer credentials of the
    /// daemon (server side) are read into [`PeerInfo`]; the client does not
    /// itself verify them — that's an application-level decision.
    pub async fn connect(path: &Path) -> Result<Self, IpcError> {
        let stream = UnixStream::connect(path).await?;
        let peer = peer::read_peer_info(&stream)?;
        Ok(Self::from_parts(stream, peer))
    }

    pub(crate) fn from_parts(stream: UnixStream, peer: PeerInfo) -> Self {
        Self {
            framed: Framed::new(stream, build_codec()),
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
    use solenoid_proto::ipc::PingResponse;

    #[test]
    fn encoded_len_under_max_is_accepted_at_compute() {
        let msg = PingResponse {
            daemon_version: "0.0.1".into(),
        };
        assert!(msg.encoded_len() < MAX_FRAME_BYTES);
    }
}
