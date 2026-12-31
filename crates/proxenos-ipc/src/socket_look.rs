// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What is at a Unix socket's path before the daemon binds there
//! (`docs/future/0020`).
//!
//! A socket file outlives the daemon that made it when that daemon is killed, so
//! a start must be able to take one over. It must not take one that a daemon
//! still listens on: that daemon would go on running, and no client could reach
//! it. Two daemons of one user with different state directories share the socket's
//! path and no lock, so only the socket itself can tell.

use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::Path;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::time::error::Elapsed;

use crate::IpcError;

/// How long one `connect(2)` may take. A live local socket answers in
/// microseconds; one that never answers must not hold a start.
const ANSWER_DEADLINE: Duration = Duration::from_secs(2);

/// How often a socket must refuse, and the pause in between, before it counts as
/// left over. macOS refuses a connection to a live listener whose queue is full
/// exactly as it refuses one to a dead socket, and a live daemon empties its queue
/// within moments. The two values are a choice: half a second in all.
const TRIES: u32 = 5;
const TRY_PAUSE: Duration = Duration::from_millis(125);

/// The file that a path leads to: its device and its inode number.
pub(crate) type SocketFile = (u64, u64);

/// One `connect(2)` to the socket at `path`, closed at once. `Err` is the deadline.
/// The callers read the answer: it differs between Linux and macOS.
pub async fn connect_once(path: &Path) -> Result<std::io::Result<()>, Elapsed> {
    tokio::time::timeout(ANSWER_DEADLINE, UnixStream::connect(path))
        .await
        .map(|connected| connected.map(drop))
}

/// The socket at `path`, or `None` where nothing is. Anything else there is an
/// error, a link too: macOS's `bind(2)` follows one.
pub(crate) fn socket_file(path: &Path) -> Result<Option<SocketFile>, IpcError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => Ok(Some((meta.dev(), meta.ino()))),
        Ok(_) => Err(IpcError::NotASocket {
            path: path.to_owned(),
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(IpcError::Bind {
            path: path.to_owned(),
            source,
        }),
    }
}

/// What one try to connect says about the socket.
#[derive(Debug)]
enum Answer {
    /// Something listens, or may listen: it accepted, its queue is full (Linux
    /// says so), or it did not answer in time.
    Listens,
    /// Refused: a dead socket, or on macOS a live one with a full queue.
    Refuses,
    /// The file went away since it was looked at.
    Gone,
    /// The connection failed in a way that says neither.
    Unclear(std::io::Error),
}

fn answer<E>(tried: Result<std::io::Result<()>, E>) -> Answer {
    use std::io::ErrorKind;
    match tried {
        Err(_) | Ok(Ok(())) => Answer::Listens,
        Ok(Err(error)) => match error.kind() {
            ErrorKind::WouldBlock => Answer::Listens,
            ErrorKind::ConnectionRefused => Answer::Refuses,
            ErrorKind::NotFound => Answer::Gone,
            _ => Answer::Unclear(error),
        },
    }
}

/// The socket at `path` that refused `tries` times and was the same file each
/// time, or `None` where nothing is, also when the file went away in between: a
/// daemon that has just ended does not stop its successor. An error where
/// something listens, where the file became another one (somebody is at work
/// there), and for anything unclear.
async fn leftover(path: &Path, tries: u32) -> Result<Option<SocketFile>, IpcError> {
    let Some(file) = socket_file(path)? else {
        return Ok(None);
    };
    for tried in 1..=tries {
        match answer(connect_once(path).await) {
            Answer::Listens => {
                return Err(IpcError::SocketInUse {
                    path: path.to_owned(),
                });
            }
            Answer::Refuses => {}
            Answer::Gone => return Ok(None),
            Answer::Unclear(source) => {
                return Err(IpcError::Bind {
                    path: path.to_owned(),
                    source,
                });
            }
        }
        if tried < tries {
            tokio::time::sleep(TRY_PAUSE).await;
        }
        match socket_file(path)? {
            None => return Ok(None),
            Some(now) if now == file => {}
            Some(_) => {
                return Err(IpcError::SocketChanged {
                    path: path.to_owned(),
                });
            }
        }
    }
    Ok(Some(file))
}

/// Make `path` free for a bind: delete a socket that is left over, and refuse
/// everything else that is there without touching it.
///
/// The last look at the file is directly before the delete. Two daemons that start
/// in the same instant can still pass each other there; only a lock could rule
/// that out, and an older proxd would not take it.
pub(crate) async fn clear_leftover(path: &Path) -> Result<(), IpcError> {
    if leftover(path, TRIES).await?.is_none() {
        return Ok(());
    }
    tracing::info!(path = %path.display(), "replacing a socket that nothing answers on");
    match std::fs::remove_file(path) {
        Err(source) if source.kind() != std::io::ErrorKind::NotFound => Err(IpcError::Bind {
            path: path.to_owned(),
            source,
        }),
        _ => Ok(()),
    }
}

/// The early look, for a start that has changed nothing yet: one try. It refuses
/// where the bind would refuse too: something listens at `path`, something other
/// than a socket is there, or the look itself fails. A socket that refuses once or
/// changes is for [`crate::Listener::bind`] to decide, which looks again.
pub async fn refuse_socket_in_use(path: &Path) -> Result<(), IpcError> {
    match leftover(path, 1).await {
        Ok(_) | Err(IpcError::SocketChanged { .. }) => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    /// What each answer means, both systems' in one table: Linux names a full
    /// queue (`WouldBlock`), macOS refuses.
    #[test]
    fn what_a_try_says_table() {
        let failed = |kind: ErrorKind| Ok(Err(Error::from(kind)));
        let rows = [
            ("accepted", Ok(Ok(())), "Listens"),
            ("no answer in time", Err(()), "Listens"),
            (
                "a full queue on Linux",
                failed(ErrorKind::WouldBlock),
                "Listens",
            ),
            (
                "dead, or a full queue on macOS",
                failed(ErrorKind::ConnectionRefused),
                "Refuses",
            ),
            ("gone", failed(ErrorKind::NotFound), "Gone"),
            (
                "not allowed",
                failed(ErrorKind::PermissionDenied),
                "Unclear",
            ),
            ("anything else", failed(ErrorKind::Other), "Unclear"),
        ];
        for (case, tried, expected) in rows {
            let said = format!("{:?}", answer(tried));
            assert!(said.starts_with(expected), "{case}: {said}");
        }
    }
}
