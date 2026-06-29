// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Unix-domain-socket IPC transport with peer credential verification.
//!
//! The daemon binds a UDS, verifies each peer's UID matches its own via the
//! platform's peer-cred mechanism (`SO_PEERCRED` on Linux, `getpeereid` on
//! macOS), and exchanges length-delimited prost frames defined in
//! `proxenos_proto::ipc`.
//!
//! Phase 1.5 shipped Unix support only. The native-Windows sandbox tier is the
//! HCS Linux-UVM backend (ADR 0013, Accepted) — there is no WSL2 path. The
//! `cfg(windows)` transport seam (named pipe + HvSocket) lands at
//! v1.0/phase-12 M12.1.
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(missing_docs)]

mod error;

pub use error::IpcError;

#[cfg(unix)]
mod codec;
#[cfg(unix)]
mod connection;
#[cfg(unix)]
mod listener;
#[cfg(unix)]
mod peer;
#[cfg(unix)]
mod user_lookup;
#[cfg(unix)]
mod vsock;

#[cfg(unix)]
pub use codec::MAX_FRAME_BYTES;
#[cfg(unix)]
pub use connection::Connection;
#[cfg(unix)]
pub use listener::{Listener, default_socket_path};
#[cfg(unix)]
pub use peer::{PeerInfo, read_peer_info};
#[cfg(unix)]
pub use user_lookup::{OsUserName, lookup_local_user};
#[cfg(unix)]
pub use vsock::AsyncVsockStream;
