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

    /// Something listens on the socket at the given path, so it was not taken
    /// over (`docs/future/0020`).
    #[error("another program listens on the socket {path}")]
    SocketInUse {
        /// The socket's path.
        path: PathBuf,
    },

    /// The socket at the given path became another file while it was looked at, or
    /// somebody took the path before the bind, so it was not taken over.
    #[error("the socket {path} changed while it was looked at")]
    SocketChanged {
        /// The socket's path.
        path: PathBuf,
    },

    /// Something other than a socket is at the socket's path. It was left as it is.
    #[error("{path} exists and is not a socket")]
    NotASocket {
        /// The path.
        path: PathBuf,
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

    /// A named pipe's server is an account `Connection::connect_pipe` does
    /// not admit (Windows, gortyn/phase-8 review W1): the pipe's owner is
    /// neither `LocalSystem` nor the caller's own account. Any local account
    /// can create a pipe name while its real server is down, so the client
    /// handle was dropped unread and nothing was sent.
    #[error(
        "refusing pipe {pipe}: it is served by {owner}, which is neither LocalSystem nor \
         this account; another local account can hold a pipe name while its server is \
         down, so nothing was sent"
    )]
    PipeServerNotAdmitted {
        /// The pipe name that was opened.
        pipe: String,
        /// The SID string of the pipe object's owner, as read.
        owner: String,
    },

    /// A name `Connection::connect_pipe` refuses to open (Windows,
    /// gortyn/phase-8 code security review, W38): not a local pipe path
    /// (`is_local_pipe_path`), or one whose name Win32's open rewrites
    /// (`pipe_name_opens_as_written`: a `/` with its `.` / `..` segments, a
    /// trailing dot or space). Opening it would reach a FILE — a drive path
    /// such as the `\.\pipe\<name>` a tokenizer leaves of `\\.\pipe\<name>` —
    /// or a pipe outside `pipe\`, a remote one included, never the local
    /// daemon. Nothing was opened.
    #[error(
        "refusing pipe {pipe:?}: it is not a local pipe path whose name Windows opens as \
         written (\\\\.\\pipe\\<name>, no '/', no trailing dot or space), so opening it \
         could reach a file or a remote pipe, not a local daemon; nothing was opened"
    )]
    PipeNameNotLocal {
        /// The name as given.
        pipe: String,
    },

    /// A named pipe's server could not be verified (Windows, review W1): the
    /// pipe's owner, or this process's own SID, could not be read. Fails
    /// closed; nothing was sent.
    #[error(
        "refusing pipe {pipe}: cannot verify which account serves it, so nothing was sent: \
         {source}"
    )]
    PipeServerUnverified {
        /// The pipe name that was opened (or about to be).
        pipe: String,
        /// The underlying read failure.
        #[source]
        source: std::io::Error,
    },
}
