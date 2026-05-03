//! UDS listener with peer-credential gating.
//!
//! On every `accept()`, the listener reads the peer's UID via the platform's
//! peer-cred mechanism and rejects connections whose UID does not match the
//! daemon's own. Rejections are logged at warn level and counted; the accept
//! loop continues so that one bad client cannot stall the daemon.
//!
//! Cleanup: `Listener::Drop` removes both the socket and the discovery file.
//! The caller is expected to hold the daemon state lock (e.g. via
//! `solenoid_store::Store`) before calling [`Listener::bind`] — that's the
//! safety argument that justifies the stale-socket retry.

use crate::connection::Connection;
use crate::error::IpcError;
use crate::peer::{self, PeerInfo, current_uid, verify_uid};

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::net::UnixListener;

const SOCKET_MODE: u32 = 0o600;
const DISCOVERY_MODE: u32 = 0o600;

/// A Unix-domain-socket listener that yields only peer-credential-verified
/// connections.
pub struct Listener {
    inner: UnixListener,
    socket_path: PathBuf,
    discovery_path: PathBuf,
    daemon_uid: u32,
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
            inner,
            socket_path,
            discovery_path,
            daemon_uid,
            rejected: AtomicU64::new(0),
        })
    }

    /// Accept the next peer-credential-verified connection.
    ///
    /// Connections whose UID does not match the daemon's are logged at warn
    /// level, the underlying stream is dropped, and `rejected_count` is
    /// incremented; the loop then continues. Returns only on a verified
    /// connection or a fatal `accept(2)` error.
    pub async fn accept(&self) -> Result<(PeerInfo, Connection), IpcError> {
        loop {
            let (stream, _addr) = self.inner.accept().await?;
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

    /// Number of connections rejected since the listener was bound.
    pub fn rejected_count(&self) -> u64 {
        self.rejected.load(Ordering::Relaxed)
    }

    /// Path of the bound socket file.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
        let _ = std::fs::remove_file(&self.discovery_path);
    }
}

/// Default socket path: `${XDG_RUNTIME_DIR}/solenoid-${uid}.sock` if the env
/// var is set, otherwise `${TMPDIR:-/tmp}/solenoid-${uid}.sock`.
pub fn default_socket_path(uid: u32) -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| std::env::var_os("TMPDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    dir.join(format!("solenoid-{uid}.sock"))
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
