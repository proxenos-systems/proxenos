// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The upstream agent client's ONE dial (gortyn/8.1, P8-7, P8-7a, P8-8).
//!
//! Both upstream `round_trip`s — the local door's (`AgentBroker`) and the
//! key-holding seat's (`mesh_agent`) — and the startup probe reach the
//! operator's agent through [`dial`], from the same `ssh_agent_socket` value:
//! a Unix socket on Unix, a named pipe (`\\.\pipe\…`) on Windows, where
//! startup refuses any other shape (`config::refuse_agent_socket_if_unusable`).
//! On Unix nothing changed: [`dial`] is the `UnixStream::connect` it replaced.
//!
//! On Windows the OpenSSH agent serves its pipe one client per instance, so
//! an open can fail `ERROR_PIPE_BUSY`; that is transient and is retried with
//! a short pause, but only until [`UPSTREAM_PROBE_DEADLINE`] from the first
//! attempt — then the dial fails `TimedOut`, which the probe reports as
//! unreachable and a request answers as `upstream_unavailable`. A missing
//! pipe is not transient and fails at once. Before the first frame, the
//! pipe's server is checked: its owner must be one of the admitted SIDs
//! (`LocalSystem`, the agent service; or this daemon's own account), else
//! the handle is dropped unread (P8-7a). Both halves live in `open_checked`,
//! platform-neutral, so a splice of either is observable on every lane.

use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// How long the startup probe waits for the upstream before reporting it
/// unreachable — and, on Windows, the bound on the busy-pipe retry for every
/// dial. A local agent answers in microseconds; a launcher that hands the
/// daemon a dead path (or a privacy layer that never answers) should not hold
/// startup longer than this.
pub(crate) const UPSTREAM_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// The pause between two opens of a busy pipe (kickoff Q2's default). The
/// agent's instance is busy for one client's exchange — microseconds to a
/// signature's milliseconds — so a few dozen retries inside the deadline is
/// enough, and none of them spin.
#[cfg(any(windows, test))]
const BUSY_RETRY_PAUSE: Duration = Duration::from_millis(25);

/// One connection to the operator's agent. One arm per platform: on Unix a
/// pipe-shaped value never reaches a dial (startup refuses it), and Windows
/// has no Unix-socket upstream.
pub(crate) enum Upstream {
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
    #[cfg(windows)]
    Pipe(tokio::net::windows::named_pipe::NamedPipeClient),
}

/// Connect to the configured upstream. Any error is "unavailable" to a door;
/// the probe renders it.
pub(crate) async fn dial(path: &Path) -> std::io::Result<Upstream> {
    #[cfg(unix)]
    {
        tokio::net::UnixStream::connect(path)
            .await
            .map(Upstream::Unix)
    }
    #[cfg(windows)]
    {
        dial_pipe(path, production_admitted()).await
    }
}

/// The Windows dial with its admitted set as a VALUE (P8-7a): production
/// passes [`production_admitted`]; a rig, which cannot run a pipe server as
/// another account, passes a set that excludes its own so its server stands
/// in for the squatter.
#[cfg(windows)]
pub(crate) async fn dial_pipe(path: &Path, admitted: &[String]) -> std::io::Result<Upstream> {
    use std::os::windows::io::AsHandle as _;
    use tokio::net::windows::named_pipe::ClientOptions;

    let mut options = ClientOptions::new();
    // Byte mode, the default: the OpenSSH agent's pipe is a byte stream.
    options.security_qos_flags(proxenos_ipc::UPSTREAM_PIPE_QOS);
    let client = open_checked(
        || options.open(path.as_os_str()),
        |client| proxenos_ipc::pipe_owner_sid(client.as_handle()),
        admitted,
        UPSTREAM_PROBE_DEADLINE,
        BUSY_RETRY_PAUSE,
    )
    .await
    .inspect_err(warn_once_if_not_admitted)?;
    Ok(Upstream::Pipe(client))
}

/// The SIDs that may serve the upstream pipe: the agent service's
/// (`LocalSystem`) and this daemon's own. Read once; if the daemon cannot
/// read its own SID, only `LocalSystem` is admitted (fail closed, WARNed).
#[cfg(windows)]
fn production_admitted() -> &'static [String] {
    static ADMITTED: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ADMITTED.get_or_init(|| {
        let mut admitted = vec![proxenos_ipc::LOCAL_SYSTEM_SID.to_owned()];
        match proxenos_ipc::current_process_user_sid() {
            Ok(sid) => admitted.push(sid),
            Err(error) => tracing::warn!(
                target: "agent",
                %error,
                "cannot read this daemon's own SID: only LocalSystem may serve the upstream agent pipe"
            ),
        }
        admitted
    })
}

/// P8-7a's WARN, once per process for EACH refusal arm: a squatted (or
/// unreadable) pipe would otherwise log on every request, and a door maps
/// every dial error to `upstream_unavailable` without logging it — this is
/// where a refusal outside the startup probe becomes visible (review D1).
#[cfg(windows)]
fn warn_once_if_not_admitted(error: &std::io::Error) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WARNED_NOT_ADMITTED: AtomicBool = AtomicBool::new(false);
    static WARNED_UNREADABLE: AtomicBool = AtomicBool::new(false);
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ServerRefusal>())
    {
        Some(ServerRefusal::NotAdmitted { owner })
            if !WARNED_NOT_ADMITTED.swap(true, Ordering::Relaxed) =>
        {
            tracing::warn!(
                target: "agent",
                owner = %owner,
                "the upstream agent pipe is served by an account that is neither LocalSystem \
                 nor this daemon's — not sending it anything (is the OpenSSH ssh-agent \
                 service running? another account can hold the pipe name while it is stopped)"
            );
        }
        Some(ServerRefusal::OwnerUnreadable { error })
            if !WARNED_UNREADABLE.swap(true, Ordering::Relaxed) =>
        {
            tracing::warn!(
                target: "agent",
                %error,
                "cannot read the upstream agent pipe's owner, so its server is not trusted — \
                 not sending it anything"
            );
        }
        _ => {}
    }
}

/// The server check's refusal, carried inside the `io::Error` (kind
/// `PermissionDenied`) so the WARN can say which arm refused and name what it
/// found. Both arms fail closed.
#[cfg(any(windows, test))]
#[derive(Debug)]
pub(crate) enum ServerRefusal {
    /// The owner read, and is neither LocalSystem nor this daemon's account.
    NotAdmitted { owner: String },
    /// The owner could not be read at all (review F5/D1).
    OwnerUnreadable { error: String },
}

#[cfg(any(windows, test))]
impl std::fmt::Display for ServerRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAdmitted { owner } => write!(
                f,
                "the pipe's server {owner} is not an admitted upstream (LocalSystem or this \
                 daemon's account)"
            ),
            Self::OwnerUnreadable { error } => write!(
                f,
                "cannot read the pipe server's owner, so it is not trusted: {error}"
            ),
        }
    }
}

#[cfg(any(windows, test))]
impl std::error::Error for ServerRefusal {}

/// Open, retrying ONLY a busy pipe and only until `deadline` from the first
/// attempt (P8-8); then read the server's owner and admit it or drop the
/// client unread (P8-7a). Generic over the opener and the owner read so the
/// two splices this milestone must discriminate — an unbounded retry, a
/// skipped check — turn a test red on every lane, not only on Windows.
///
/// An owner that cannot be read is a refusal too: the check fails closed, as
/// `ServerRefusal::OwnerUnreadable` (gortyn/8.1 review F5, D1).
#[cfg(any(windows, test))]
pub(crate) async fn open_checked<C>(
    mut open: impl FnMut() -> std::io::Result<C>,
    owner_of: impl Fn(&C) -> std::io::Result<String>,
    admitted: &[String],
    deadline: Duration,
    pause: Duration,
) -> std::io::Result<C> {
    let started = tokio::time::Instant::now();
    let client = loop {
        match open() {
            Ok(client) => break client,
            Err(error) if error.raw_os_error() == Some(proxenos_ipc::ERROR_PIPE_BUSY) => {
                let elapsed = started.elapsed();
                if elapsed >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("no answer within {deadline:?}: the pipe stayed busy"),
                    ));
                }
                tokio::time::sleep(pause.min(deadline - elapsed)).await;
            }
            Err(error) => return Err(error),
        }
    };
    // Fail closed, and say which check refused: a raw OS error here (access
    // denied reading the owner) would read as an unreachable agent.
    let owner = owner_of(&client).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            ServerRefusal::OwnerUnreadable {
                error: error.to_string(),
            },
        )
    })?;
    if !proxenos_ipc::pipe_server_admitted(&owner, admitted) {
        drop(client);
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            ServerRefusal::NotAdmitted { owner },
        ));
    }
    Ok(client)
}

impl AsyncRead for Upstream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            #[cfg(windows)]
            Self::Pipe(pipe) => Pin::new(pipe).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Upstream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            #[cfg(windows)]
            Self::Pipe(pipe) => Pin::new(pipe).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_flush(cx),
            #[cfg(windows)]
            Self::Pipe(pipe) => Pin::new(pipe).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            Self::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            #[cfg(windows)]
            Self::Pipe(pipe) => Pin::new(pipe).poll_shutdown(cx),
        }
    }
}

#[cfg(test)]
#[path = "upstream_tests.rs"]
mod tests;
