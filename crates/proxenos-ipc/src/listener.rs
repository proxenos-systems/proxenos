// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Connection listener with peer-credential gating.
//!
//! Two transports as of 4.5b. UDS (Phase 1.5+) is the original:
//! the daemon binds a Unix-domain socket under
//! `$XDG_RUNTIME_DIR`, writes the absolute path to a discovery
//! file for clients, and verifies each accepted peer's UID
//! matches the daemon's via `SO_PEERCRED` (Linux) or
//! `getpeereid` (macOS). UID-mismatched peers are rejected and
//! counted; the loop continues so one bad client can't stall
//! the daemon.
//!
//! Vsock (4.5b) is the macOS-side addition: the daemon binds a
//! vsock listener at (CID=2, port=52000) for AVF guest VMs'
//! control channels. Vsock has no peer-credential mechanism —
//! authorization runs through the `SandboxControlHello` nonce
//! check at the kernel layer instead. The connecting guest's
//! CID is recorded in `PeerInfo.cid` for attribution lookups.
//!
//! The two transports share one `Listener` type with an enum
//! inner; `accept()` dispatches and constructs the right
//! `PeerInfo` shape per transport. UDS gets a bind + discovery
//! file; vsock has no on-disk artifact. `Listener::Drop` removes
//! the UDS socket + discovery file when present.

use crate::connection::Connection;
use crate::error::IpcError;
use crate::peer::{self, PeerInfo, current_uid, verify_uid};
use crate::vsock::AsyncVsockListener;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::net::UnixListener;

const SOCKET_MODE: u32 = 0o600;
const DISCOVERY_MODE: u32 = 0o600;

/// Inner-listener type-erased dispatch. Either UDS or vsock; the
/// public `Listener` API is the same.
enum ListenerInner {
    Unix(UnixListener),
    Vsock(AsyncVsockListener),
}

/// A stream-socket listener that yields peer-credential-verified
/// (UDS) or nonce-verified-by-handshake (vsock) connections.
pub struct Listener {
    inner: ListenerInner,
    /// UDS socket path, present only when `inner` is Unix. Used
    /// by [`Listener::socket_path`] and `Drop` cleanup.
    socket_path: Option<PathBuf>,
    /// UDS discovery file, removed on drop. None for vsock.
    discovery_path: Option<PathBuf>,
    /// Daemon's own UID; checked against UDS peers' UIDs. Unused
    /// for vsock.
    daemon_uid: u32,
    /// Synthetic identifier for vsock listeners (e.g.,
    /// "vsock://2:52000"); returned by [`Listener::socket_path`]
    /// for log lines.
    vsock_path: Option<PathBuf>,
    rejected: AtomicU64,
}

impl Listener {
    /// Bind a UDS at `socket_path` and write the discovery file at
    /// `discovery_path` containing the absolute socket path.
    ///
    /// Both files are chmodded to `0600`. On `EADDRINUSE`, attempts a single
    /// retry after unlinking the stale socket — the caller's daemon-state
    /// lockfile is what makes that safe.
    pub async fn bind(socket_path: PathBuf, discovery_path: PathBuf) -> Result<Self, IpcError> {
        let daemon_uid = current_uid();

        let inner = match UnixListener::bind(&socket_path) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                std::fs::remove_file(&socket_path).map_err(|src| IpcError::Bind {
                    path: socket_path.clone(),
                    source: src,
                })?;
                UnixListener::bind(&socket_path).map_err(|src| IpcError::Bind {
                    path: socket_path.clone(),
                    source: src,
                })?
            }
            Err(e) => {
                return Err(IpcError::Bind {
                    path: socket_path.clone(),
                    source: e,
                });
            }
        };

        std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(SOCKET_MODE))?;
        write_discovery_file(&discovery_path, &socket_path)?;

        Ok(Self {
            inner: ListenerInner::Unix(inner),
            socket_path: Some(socket_path),
            discovery_path: Some(discovery_path),
            daemon_uid,
            vsock_path: None,
            rejected: AtomicU64::new(0),
        })
    }

    /// Bind a vsock listener at `(cid, port)` (4.5b).
    ///
    /// On macOS, the daemon binds at `cid = VMADDR_CID_HOST = 2`,
    /// `port = 52000` for AVF guest VMs to dial in. On Linux,
    /// `cid = VMADDR_CID_ANY = 0xFFFFFFFF` accepts from any guest
    /// (currently unused in production; available for future
    /// QEMU-based sandboxes).
    ///
    /// No on-disk artifact is created; vsock listeners discover
    /// each other via the well-known port instead of a file path.
    pub async fn bind_vsock(cid: u32, port: u32) -> Result<Self, IpcError> {
        let inner = AsyncVsockListener::bind(cid, port).map_err(|e| IpcError::Bind {
            path: PathBuf::from(format!("vsock://{cid}:{port}")),
            source: e,
        })?;
        Ok(Self {
            inner: ListenerInner::Vsock(inner),
            socket_path: None,
            discovery_path: None,
            daemon_uid: 0, // unused for vsock; documented in PeerInfo
            vsock_path: Some(PathBuf::from(format!("vsock://{cid}:{port}"))),
            rejected: AtomicU64::new(0),
        })
    }

    /// Accept the next connection.
    ///
    /// **UDS**: peer-cred verifies UID; rejects mismatches with a
    /// warn-log + counter increment, continues the loop. Returns
    /// only on a UID-verified connection or a fatal `accept(2)`
    /// error.
    ///
    /// **Vsock**: no peer-cred verification (vsock has no UID).
    /// Returns on the first successful accept; per-connection
    /// authorization runs through the kernel's
    /// `SandboxControlHello` nonce check downstream.
    pub async fn accept(&self) -> Result<(PeerInfo, Connection), IpcError> {
        match &self.inner {
            ListenerInner::Unix(listener) => self.accept_unix(listener).await,
            ListenerInner::Vsock(listener) => self.accept_vsock(listener).await,
        }
    }

    async fn accept_unix(&self, inner: &UnixListener) -> Result<(PeerInfo, Connection), IpcError> {
        loop {
            let (stream, _addr) = inner.accept().await?;
            let peer = match peer::read_peer_info(&stream) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(error = %e, "failed to read peer credentials; closing");
                    self.rejected.fetch_add(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                }
            };
            if verify_uid(peer.uid, self.daemon_uid).is_err() {
                tracing::warn!(
                    rejected_uid = peer.uid,
                    daemon_uid = self.daemon_uid,
                    "rejecting peer with mismatched uid"
                );
                self.rejected.fetch_add(1, Ordering::Relaxed);
                drop(stream);
                continue;
            }
            return Ok((peer, Connection::from_parts(stream, peer)));
        }
    }

    async fn accept_vsock(
        &self,
        inner: &AsyncVsockListener,
    ) -> Result<(PeerInfo, Connection), IpcError> {
        let (stream, addr) = inner.accept().await?;
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(addr.cid()),
        };
        Ok((peer, Connection::from_parts(stream, peer)))
    }

    /// Number of connections rejected since the listener was bound.
    pub fn rejected_count(&self) -> u64 {
        self.rejected.load(Ordering::Relaxed)
    }

    /// Path of the bound socket, or synthetic vsock URL for vsock
    /// listeners. Used for log lines.
    pub fn socket_path(&self) -> &Path {
        self.socket_path
            .as_deref()
            .or(self.vsock_path.as_deref())
            .expect("listener has either a socket_path or a vsock_path")
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(p) = &self.socket_path {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = &self.discovery_path {
            let _ = std::fs::remove_file(p);
        }
        // Vsock listeners have no on-disk artifact to clean.
    }
}

/// Default socket path: `${XDG_RUNTIME_DIR}/proxenos-${uid}.sock` if the env
/// var is set, otherwise `${TMPDIR:-/tmp}/proxenos-${uid}.sock`.
pub fn default_socket_path(uid: u32) -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| std::env::var_os("TMPDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    dir.join(format!("proxenos-{uid}.sock"))
}

fn write_discovery_file(path: &Path, socket_path: &Path) -> Result<(), IpcError> {
    use std::io::Write;
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "discovery path has no parent directory",
        )
    })?;
    std::fs::create_dir_all(parent)?;

    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(socket_path.as_os_str().as_encoded_bytes())?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(DISCOVERY_MODE))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}
