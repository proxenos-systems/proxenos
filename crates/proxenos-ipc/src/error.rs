// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use std::path::PathBuf;

/// Errors produced by the IPC transport layer.
///
/// Wire-protocol error code strings (`proxenos_proto::ipc::Error.code`) are
/// chosen by the daemon when constructing server frames; this type is the
/// internal Rust error and is not part of the wire-format invariant.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// I/O error not otherwise classified.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    /// Failed to bind the listener socket at the given path.
    #[error("failed to bind socket at {path}: {source}")]
    Bind {
        /// The socket path that bind was attempted against.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Could not read peer credentials for a connection.
    #[error("peer credential check failed: {0}")]
    PeerCred(#[source] std::io::Error),

    /// A frame's encoded length exceeds the configured maximum.
    #[error("frame too large: {size} bytes (max {max} bytes)")]
    FrameTooLarge {
        /// The offending frame size, when known. Zero when the codec rejected
        /// a length prefix without exposing the parsed value.
        size: usize,
        /// The configured maximum frame size.
        max: usize,
    },

    /// A protobuf payload could not be decoded.
    #[error("decode error: {0}")]
    Decode(#[from] prost::DecodeError),

    /// A protobuf payload could not be encoded.
    #[error("encode error: {0}")]
    Encode(#[from] prost::EncodeError),

    /// The peer closed the connection while a frame was being read.
    #[error("connection closed by peer")]
    PeerClosed,
}
