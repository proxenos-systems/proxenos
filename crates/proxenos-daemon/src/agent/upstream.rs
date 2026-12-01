// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The upstream agent client's ONE dial (gortyn/8.1, P8-7, P8-7a, P8-8).
//!
//! Both upstream `round_trip`s — the local door's (`AgentBroker`) and the
//! key-holding seat's (`mesh_ssh_agent`) — and the startup probe reach the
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
//! pipe is checked: its OWNER must be one of the admitted SIDs (`LocalSystem`,
//! the agent service; or this daemon's own account), else the handle is
//! dropped unread (P8-7a). The owner is the pipe object's, its first
//! instance's creator; that it names the server rests on the agent's DACL
//! denying other accounts `FILE_CREATE_PIPE_INSTANCE` (gortyn/phase-8 review
//! W25; the full statement is `proxenos_ipc`'s `pipe_server` module). The
//! open and the owner read are synchronous Win32 calls, so they run off the
//! async runtime under an outer timer that ends the dial the same way
//! (gortyn/phase-8 review W52). All of
//! it lives in `open_checked`, platform-neutral, so a splice of any half is
//! observable on every lane.

use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// How long the startup probe waits for the upstream before reporting it
/// unreachable — and, on Windows, the bound on the busy-pipe retry for every
/// dial, and (one busy pause later, [`UPSTREAM_DIAL_BOUND`]) on the open
/// itself (gortyn/phase-8 review W52). A local agent answers in microseconds;
/// a launcher that hands the daemon a dead path (or a privacy layer that never
/// answers) should not hold startup longer than this.
pub(crate) const UPSTREAM_PROBE_DEADLINE: Duration = Duration::from_secs(2);

/// The pause between two opens of a busy pipe (kickoff Q2's default). The
/// agent's instance is busy for one client's exchange — microseconds to a
/// signature's milliseconds — so a few dozen retries inside the deadline is
/// enough, and none of them spin.
const BUSY_RETRY_PAUSE: Duration = Duration::from_millis(25);

/// The longest a Windows dial takes to answer: the deadline plus one busy
/// pause, where `open_checked`'s outer timer ends an open or owner read that
/// has not returned — 2.025 s (gortyn/phase-8 review W52). Also the bound
/// `main` gives the runtime's blocking jobs at exit (Astra review A8-04).
pub(crate) const UPSTREAM_DIAL_BOUND: Duration =
    UPSTREAM_PROBE_DEADLINE.saturating_add(BUSY_RETRY_PAUSE);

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
///
/// `hold` is the caller's claim on the connection it is opening — the mesh
/// tenant's upstream slot, or `()` where nothing is counted — and is held
/// until the OPEN returns, not merely until the dial answers (Astra review
/// A8-04). On Windows that is until the blocking open and owner read return,
/// which can be after the dial's timer has answered `TimedOut`
/// (`open_checked`), so a stalled open stays counted for as long as it
/// lives. On Unix `connect` is async: a dial that is dropped cancels it, so
/// nothing outlives the dial and `hold` goes when `connect` returns.
pub(crate) async fn dial(
    path: &Path,
    hold: impl Clone + Send + 'static,
) -> std::io::Result<Upstream> {
    #[cfg(unix)]
    {
        let connected = tokio::net::UnixStream::connect(path).await;
        drop(hold);
        connected.map(Upstream::Unix)
    }
    #[cfg(windows)]
    {
        dial_pipe(path, production_admitted(), hold).await
    }
}

/// The Windows dial with its admitted set as a VALUE (P8-7a): production
/// passes [`production_admitted`]; a rig, which cannot run a pipe server as
/// another account, passes a set that excludes its own so its server stands
/// in for the squatter. `hold` is [`dial`]'s, handed to every attempt.
#[cfg(windows)]
pub(crate) async fn dial_pipe(
    path: &Path,
    admitted: &[String],
    hold: impl Clone + Send + 'static,
) -> std::io::Result<Upstream> {
    use std::os::windows::io::AsHandle as _;
    use tokio::net::windows::named_pipe::ClientOptions;

    let mut options = ClientOptions::new();
    // Byte mode, the default: the OpenSSH agent's pipe is a byte stream.
    options.security_qos_flags(proxenos_ipc::UPSTREAM_PIPE_QOS);
    // Owned: each attempt runs on the blocking pool (`open_checked`).
    let path = path.to_owned();
    let client = open_checked(
        move || options.open(path.as_os_str()),
        |client: &tokio::net::windows::named_pipe::NamedPipeClient| {
            proxenos_ipc::pipe_owner_sid(client.as_handle())
        },
        admitted,
        UPSTREAM_PROBE_DEADLINE,
        BUSY_RETRY_PAUSE,
        hold,
    )
    .await
    .inspect_err(warn_once_if_not_admitted)?;
    Ok(Upstream::Pipe(client))
}

/// The SIDs that may serve the upstream pipe: the agent service's
/// (`LocalSystem`) and this daemon's own. Read once; if the daemon cannot
/// read its own SID, only `LocalSystem` is admitted (fail closed, WARNed).
///
/// Why this daemon's own SID (gortyn/phase-8 review W24, kept by the
/// operator's ruling of 2026-10-16): a user-run agent — a password manager's
/// SSH agent such as Bitwarden's — serves its pipe as the user, and is a
/// legitimate Windows upstream. The residual: any process of this account,
/// at any integrity level the OS lets create the name, that creates the
/// configured pipe while the agent is stopped is admitted as the agent and
/// receives this daemon's sign requests (`proxenos_ipc`'s `pipe_server`
/// module states it beside the check).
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
///
/// A third arm (gortyn/phase-8 review W26): an OPEN that fails for a reason
/// other than a missing pipe — above all `ERROR_ACCESS_DENIED`, the shape of
/// another account holding the name with a DACL that shuts this one out —
/// WARNs once too ([`open_failure_warning`]). A missing pipe stays silent: the
/// agent is simply not running, which the startup probe already reports.
/// Logging only; the dial fails exactly as before. Which error warns, and the
/// once-per-arm latches, are [`dial_warning`]'s, platform-neutral; this is
/// only the WARN lines.
#[cfg(windows)]
fn warn_once_if_not_admitted(error: &std::io::Error) {
    static LATCHES: DialWarnLatches = DialWarnLatches::new();
    match dial_warning(error, &LATCHES) {
        Some(DialWarning::NotAdmitted { owner }) => {
            tracing::warn!(
                target: "agent",
                owner = %owner,
                "the upstream agent pipe is served by an account that is neither LocalSystem \
                 nor this daemon's — not sending it anything (is the OpenSSH ssh-agent \
                 service running? another account can hold the pipe name while it is stopped)"
            );
        }
        Some(DialWarning::OwnerUnreadable { error: reason }) => {
            tracing::warn!(
                target: "agent",
                error = %reason,
                "cannot read the upstream agent pipe's owner, so its server is not trusted — \
                 not sending it anything"
            );
        }
        Some(DialWarning::OpenFailed(warning)) => {
            tracing::warn!(target: "agent", %error, "{warning}");
        }
        None => {}
    }
}

/// The dial's warn-once latches, one per WARN arm: set by the first WARN of
/// its arm, never cleared (a process-lifetime `static` in production).
#[cfg(any(windows, test))]
pub(crate) struct DialWarnLatches {
    not_admitted: std::sync::atomic::AtomicBool,
    unreadable: std::sync::atomic::AtomicBool,
    open_failed: std::sync::atomic::AtomicBool,
}

#[cfg(any(windows, test))]
impl DialWarnLatches {
    pub(crate) const fn new() -> Self {
        use std::sync::atomic::AtomicBool;
        Self {
            not_admitted: AtomicBool::new(false),
            unreadable: AtomicBool::new(false),
            open_failed: AtomicBool::new(false),
        }
    }
}

/// What [`dial_warning`] says to WARN.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DialWarning<'a> {
    /// P8-7a: the owner read, and is not admitted.
    NotAdmitted { owner: &'a str },
    /// P8-7a: the owner could not be read.
    OwnerUnreadable { error: &'a str },
    /// W26: the open itself failed ([`open_failure_warning`]'s text).
    OpenFailed(&'static str),
}

/// The dial error's WARN, or `None` (gortyn/phase-8 review W26; P8-7a's two
/// refusal arms): the server check's refusal WARNs once per arm; any other
/// error WARNs once in all, and only when [`open_failure_warning`] says it
/// warns — a silent error (a missing or busy pipe, the deadline) does not
/// spend the latch. Pure over `latches`, so its table runs on every lane and
/// the Windows glue only prints what it returns.
#[cfg(any(windows, test))]
pub(crate) fn dial_warning<'a>(
    error: &'a std::io::Error,
    latches: &DialWarnLatches,
) -> Option<DialWarning<'a>> {
    use std::sync::atomic::Ordering;
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ServerRefusal>())
    {
        Some(ServerRefusal::NotAdmitted { owner })
            if !latches.not_admitted.swap(true, Ordering::Relaxed) =>
        {
            Some(DialWarning::NotAdmitted { owner })
        }
        Some(ServerRefusal::OwnerUnreadable { error })
            if !latches.unreadable.swap(true, Ordering::Relaxed) =>
        {
            Some(DialWarning::OwnerUnreadable { error })
        }
        Some(_) => None,
        None => match open_failure_warning(error) {
            Some(warning) if !latches.open_failed.swap(true, Ordering::Relaxed) => {
                Some(DialWarning::OpenFailed(warning))
            }
            _ => None,
        },
    }
}

/// `ERROR_FILE_NOT_FOUND` (winerror.h): no pipe of that name — the agent is
/// not running. Ungated literals, as `proxenos_ipc::ERROR_PIPE_BUSY` is, so the
/// classifier's table runs on every lane.
#[cfg(any(windows, test))]
const ERROR_FILE_NOT_FOUND: i32 = 2;

/// `ERROR_ACCESS_DENIED` (winerror.h): the pipe exists and its DACL refuses
/// this account.
#[cfg(any(windows, test))]
const ERROR_ACCESS_DENIED: i32 = 5;

/// What the upstream dial WARNs (once) for an open that failed with an OS
/// error, or `None` to stay silent (gortyn/phase-8 review W26): a missing pipe
/// (the startup probe's report) and a busy one (retried, then a `TimedOut`
/// with no OS code) are not warned; access denied names the likely cause;
/// any other OS error is warned plainly. An error with no OS code — the
/// server check's refusals, the deadline's `TimedOut` — is not this arm's.
/// Pure, so its table runs on every lane.
#[cfg(any(windows, test))]
pub(crate) fn open_failure_warning(error: &std::io::Error) -> Option<&'static str> {
    match error.raw_os_error()? {
        ERROR_FILE_NOT_FOUND | proxenos_ipc::ERROR_PIPE_BUSY => None,
        ERROR_ACCESS_DENIED => Some(
            "the upstream agent pipe exists but refuses this account (access denied): \
             another account may hold the agent pipe's name — not sending it anything \
             (is the OpenSSH ssh-agent service running? further open failures are not \
             re-warned)",
        ),
        _ => Some(
            "cannot open the upstream agent pipe — not sending it anything (further open \
             failures are not re-warned)",
        ),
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
                "the pipe's owner {owner} (the account that created it) is not an admitted \
                 upstream (LocalSystem or this daemon's account)"
            ),
            Self::OwnerUnreadable { error } => write!(
                f,
                "cannot read the pipe's owner, so its server is not trusted: {error}"
            ),
        }
    }
}

#[cfg(any(windows, test))]
impl std::error::Error for ServerRefusal {}

/// Open, retrying ONLY a busy pipe and only until `deadline` from the first
/// attempt (P8-8); then read the server's owner and admit it or drop the
/// client unread (P8-7a). Generic over the opener and the owner read so the
/// splices this milestone must discriminate — an unbounded retry, a skipped
/// check, an unbounded open — turn a test red on every lane, not only on
/// Windows.
///
/// An owner that cannot be read is a refusal too: the check fails closed, as
/// `ServerRefusal::OwnerUnreadable` (gortyn/8.1 review F5, D1).
///
/// The bound on the open itself (gortyn/phase-8 review W52, operator ruling
/// 2026-10-16). `open` and `owner_of` are SYNCHRONOUS calls (`CreateFileW`,
/// `GetSecurityInfo`) that no timer can preempt on the runtime's thread, so
/// each attempt — the open and, when it succeeds, the owner read — runs on the
/// blocking pool, and an outer timer ends the dial `TimedOut` "no answer
/// within" the deadline, which the probe reports as unreachable and a request
/// answers as `upstream_unavailable`, exactly as the busy deadline does. The
/// outer timer runs one busy `pause` past the deadline: at the deadline
/// itself the busy retry makes its last attempt and answers with its own
/// wording ("the pipe stayed busy"), which a timer at the same instant would
/// race. So a dial answers within `deadline + pause` whatever the open does.
///
/// Residual, stated: a blocking open the timer abandoned cannot be cancelled.
/// Its pool thread stays in `CreateFileW` (or `GetSecurityInfo`) until the
/// call returns; if it ever does, the handle it returns (and its owner read)
/// is the detached task's output, which nothing awaits, so it is dropped
/// there unread — no byte is ever written to a handle that arrives after the
/// timer fired. Each stalled dial holds one pool thread for as long as the OS
/// call stalls, and holds the caller's `hold` with it: every attempt carries
/// a clone that is released only when that attempt RETURNS, never when the
/// timer fires (Astra review A8-04). So the mesh tenant's stalled opens stay
/// counted against its upstream bound (`AGENT_UPSTREAM_CONNECTION_LIMIT`,
/// 128, under tokio's default 512-thread blocking pool) instead of escaping
/// it; the startup probe's one dial counts nothing, and the local door has
/// no Windows caller. An open that never returns holds its slot until proxd
/// exits, so a wedged agent pipe fills the tenant to its 128 and the tenant
/// then answers `upstream_unavailable` until a restart. At exit `main` waits
/// for such a thread only up to [`UPSTREAM_DIAL_BOUND`], then the process
/// ends without it.
#[cfg(any(windows, test))]
pub(crate) async fn open_checked<C: Send + 'static>(
    open: impl Fn() -> std::io::Result<C> + Send + Sync + 'static,
    owner_of: impl Fn(&C) -> std::io::Result<String> + Send + Sync + 'static,
    admitted: &[String],
    deadline: Duration,
    pause: Duration,
    hold: impl Clone + Send + 'static,
) -> std::io::Result<C> {
    let open = std::sync::Arc::new(open);
    let owner_of = std::sync::Arc::new(owner_of);
    let started = tokio::time::Instant::now();
    let attempts = async {
        loop {
            let (open, owner_of, held) = (open.clone(), owner_of.clone(), hold.clone());
            let attempt = tokio::task::spawn_blocking(move || {
                // Released at the end of THIS closure, after the open and the
                // owner read have returned, wherever the dial is by then.
                let _held = held;
                open().map(|client| {
                    let owner = owner_of(&client);
                    (client, owner)
                })
            })
            .await;
            let attempt = match attempt {
                Ok(attempt) => attempt,
                Err(join) if join.is_panic() => std::panic::resume_unwind(join.into_panic()),
                Err(join) => Err(std::io::Error::other(join)),
            };
            match attempt {
                Ok(opened) => break Ok(opened),
                Err(error) if error.raw_os_error() == Some(proxenos_ipc::ERROR_PIPE_BUSY) => {
                    let elapsed = started.elapsed();
                    if elapsed >= deadline {
                        break Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            format!("no answer within {deadline:?}: the pipe stayed busy"),
                        ));
                    }
                    tokio::time::sleep(pause.min(deadline - elapsed)).await;
                }
                Err(error) => break Err(error),
            }
        }
    };
    let (client, owner) = tokio::time::timeout(deadline + pause, attempts)
        .await
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "no answer within {deadline:?}: the pipe's open or owner read did not return"
                ),
            )
        })??;
    // Fail closed, and say which check refused: a raw OS error here (access
    // denied reading the owner) would read as an unreachable agent.
    let owner = owner.map_err(|error| {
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
