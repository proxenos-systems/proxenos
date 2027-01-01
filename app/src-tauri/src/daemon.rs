// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Daemon-connection Tauri commands (macOS-gated with the rest of the
//! runtime half).
//!
//! The app is an ordinary IPC client of `proxd`: socket discovery via
//! the state-dir `socket-path` file (the test-client's exact
//! convention; on Windows the daemon's one pipe name), one long-lived session per connection, every
//! consequential operation gated daemon-side by the session's
//! capabilities. Nothing here adds authority — a failure to connect
//! is a pane state, not an app error.

use crate::types::{AppError, DaemonStatus, SessionCapability};
use proxenos_ipc::{Connection, IpcError};
use proxenos_proto::ipc as proto;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::Emitter;
use tokio::sync::{Mutex, MutexGuard};

/// Emitted (payload: the dropped session's id) when a command finds the
/// daemon connection dead and the slot drops the session. Keep in lockstep
/// with SESSION_DROPPED_EVENT in app/src/lib/daemon.svelte.ts.
pub(crate) const SESSION_DROPPED_EVENT: &str = "daemon-session-dropped";

/// One open daemon session and the identity facts the status pane
/// shows. Owned by [`DaemonState`]; dropped on disconnect (the daemon
/// expires the session with the connection).
pub(crate) struct DaemonSession {
    conn: Connection,
    /// Monotonic per-connection request id (the frame protocol's
    /// correlation field).
    next_request_id: u64,
    session_id: String,
    user_handle: String,
    capabilities_issued: u32,
    socket_path: PathBuf,
    /// The resolved state dir the socket was discovered in. The discovery
    /// convention (`socket-path` lives in the daemon's own state dir) makes
    /// this the CONNECTED daemon's state dir — the config.toml the 6.3
    /// selection surface reads/writes, never the default dir blindly. On Windows
    /// there is no such file, and nothing shows that the daemon uses this dir:
    /// [`connected_state_dir`] looks before it gives it out.
    state_dir: PathBuf,
    daemon_version: String,
    /// Why no sandbox can start on the daemon's computer. The daemon looks once, at
    /// its start, so what it said at connect holds for the session.
    sandbox_unavailable_reason: Option<String>,
    /// Discovered session capability ids by grant kind (the
    /// test-client's per-call discovery, cached for the session's
    /// lifetime — session-bound caps live exactly as long as we do).
    cap_cache: HashMap<String, String>,
    /// Set by `round_trip` (to the FIRST such error's text — the cause, not a
    /// later echo of it) when the CONNECTION failed —
    /// a send error, a read error, or the daemon closing it — never for a
    /// protocol oddity or a wire error code, which leave a live session
    /// usable. A session with this set is dropped (and the drop logged) when
    /// the [`SessionSlot`] holding it is released.
    transport_failure: Option<String>,
}

/// Tauri-managed state: the (at most one) open daemon session.
///
/// The slot is private: every command reaches it through [`Self::lock`], so
/// no path can hold the session without the [`SessionSlot`] that drops it
/// when its connection has died (future/0197).
#[derive(Default)]
pub struct DaemonState {
    session: Mutex<Option<DaemonSession>>,
    /// The handle `SessionSlot` emits [`SESSION_DROPPED_EVENT`] through;
    /// installed once at app setup, absent in tests.
    app: OnceLock<tauri::AppHandle>,
}

impl DaemonState {
    /// Lock the session slot.
    pub(crate) async fn lock(&self) -> SessionSlot<'_> {
        SessionSlot {
            slot: self.session.lock().await,
            app: self.app.get(),
        }
    }

    /// Install the event handle (app setup; a second call is a no-op).
    pub(crate) fn set_app_handle(&self, app: tauri::AppHandle) {
        let _ = self.app.set(app);
    }
}

/// The locked session slot. Releasing it drops a session whose connection
/// died during the hold and tells the frontend, so the sidebar stops
/// reading "connected" over panes that fail with a broken pipe. One site for
/// every command, instead of each one handling transport death itself.
pub(crate) struct SessionSlot<'a> {
    slot: MutexGuard<'a, Option<DaemonSession>>,
    app: Option<&'a tauri::AppHandle>,
}

impl Deref for SessionSlot<'_> {
    type Target = Option<DaemonSession>;
    fn deref(&self) -> &Self::Target {
        &self.slot
    }
}

impl DerefMut for SessionSlot<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slot
    }
}

impl Drop for SessionSlot<'_> {
    fn drop(&mut self) {
        let Some(dead) = self.slot.take_if(|s| s.transport_failure.is_some()) else {
            return;
        };
        // The app's own record of the drop (future/0197 option 3): the
        // socket and the transport error's text — an i/o error string, no
        // request or credential bytes.
        tracing::warn!(
            socket = %dead.socket_path.display(),
            error = dead.transport_failure.as_deref().unwrap_or_default(),
            "daemon connection lost; dropping the session (Connect opens a new one)"
        );
        // Emitted while the lock is still held, so the event precedes any
        // later connect's reply. The payload names the session that died:
        // the frontend ignores it unless that is still the session it shows.
        if let Some(app) = self.app {
            let _ = app.emit(SESSION_DROPPED_EVENT, &dead.session_id);
        }
    }
}

impl DaemonSession {
    /// The discovered daemon socket (the attach module opens its own
    /// connections to the same daemon).
    pub(crate) fn socket_path(&self) -> &std::path::Path {
        &self.socket_path
    }

    /// This session's id: the identity a pane snapshots when it opens an
    /// editor, so a write can refuse a draft opened under another session.
    pub(crate) fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The version the daemon reported at connect (`PingResponse`; empty when
    /// it reported none — the proto3 string has no presence).
    pub(crate) fn daemon_version(&self) -> &str {
        &self.daemon_version
    }

    fn at(&self) -> ConnectedAt {
        ConnectedAt {
            state_dir: self.state_dir.clone(),
            socket: self.socket_path.clone(),
        }
    }

    fn status(&self) -> DaemonStatus {
        DaemonStatus {
            connected: true,
            daemon_version: Some(self.daemon_version.clone()),
            session_id: Some(self.session_id.clone()),
            user_handle: Some(self.user_handle.clone()),
            capabilities_issued: Some(self.capabilities_issued),
            socket_path: Some(self.socket_path.display().to_string()),
            sandbox_unavailable_reason: self.sandbox_unavailable_reason.clone(),
        }
    }

    /// What a status ping's outcome reports. A ping that finds the
    /// CONNECTION dead reports disconnected and leaves the drop (and its WARN
    /// and event) to the slot guard, like every other command. A ping a live
    /// daemon answers oddly (a wire error, an odd frame) reports CONNECTED,
    /// with a WARN: the session stays in the slot, so the frontend must keep
    /// showing it — an error here would read as disconnected there
    /// (`transition`'s catch) and hide the jobs while the job watchers keep
    /// polling the kept session.
    fn status_after(&self, ping: Result<proto::server_frame::Body, AppError>) -> DaemonStatus {
        match ping {
            Ok(_) => self.status(),
            Err(_) if self.transport_failure.is_some() => DaemonStatus::disconnected(),
            Err(e) => {
                tracing::warn!(
                    code = %e.code,
                    error = %e.message,
                    "daemon answered the status ping oddly; keeping the session"
                );
                self.status()
            }
        }
    }

    pub(crate) async fn round_trip(
        &mut self,
        body: proto::client_frame::Body,
    ) -> Result<proto::server_frame::Body, AppError> {
        self.next_request_id += 1;
        let frame = proto::ClientFrame {
            request_id: self.next_request_id,
            body: Some(body),
        };
        if let Err(e) = self.conn.send(&frame).await {
            let message = format!("send to daemon: {e}");
            // A frame the codec refuses to encode never reached the wire.
            if !matches!(e, IpcError::Encode(_) | IpcError::FrameTooLarge { .. }) {
                self.transport_failure
                    .get_or_insert_with(|| message.clone());
            }
            return Err(AppError::local("io", message));
        }
        let resp: proto::ServerFrame = match self.conn.recv().await {
            Ok(Some(resp)) => resp,
            Ok(None) => {
                let message = "daemon closed the connection";
                self.transport_failure.get_or_insert_with(|| message.into());
                return Err(AppError::local("io", message));
            }
            Err(e) => {
                let message = format!("recv from daemon: {e}");
                // An undecodable frame is a protocol oddity: the frame was
                // read whole, the length-prefixed stream is still aligned and
                // the session still holds its capabilities. An OVERSIZED one
                // is not: the codec refuses its length prefix without
                // consuming the body and ends the stream.
                if !matches!(e, IpcError::Decode(_)) {
                    self.transport_failure
                        .get_or_insert_with(|| message.clone());
                }
                return Err(AppError::local("io", message));
            }
        };
        // The daemon's shutdown notice: a server-initiated frame
        // (request_id 0) carrying `unavailable`, after which it closes this
        // session and the connection. The request it answers instead of is
        // lost, and so is the session — transport death, not a refusal.
        if let Some(proto::server_frame::Body::Error(e)) = &resp.body
            && resp.request_id == 0
            && e.code == "unavailable"
        {
            self.transport_failure
                .get_or_insert_with(|| format!("daemon shut down: {}", e.message));
        }
        match resp.body {
            Some(proto::server_frame::Body::Error(e)) => Err(AppError {
                code: e.code,
                message: e.message,
            }),
            Some(body) => Ok(body),
            None => Err(AppError::local("io", "empty server frame")),
        }
    }

    /// The session's capability id for `grant_kind`, discovered via
    /// `ListCapabilities` and cached. The daemon re-validates on every
    /// use, so a stale cache entry (revoked mid-session) surfaces as
    /// the operation's own wire error, never silent authority.
    pub(crate) async fn session_cap(&mut self, grant_kind: &str) -> Result<String, AppError> {
        if let Some(id) = self.cap_cache.get(grant_kind) {
            return Ok(id.clone());
        }
        let resp = self
            .round_trip(proto::client_frame::Body::ListCapabilities(
                proto::ListCapabilitiesRequest {
                    scope: "session".into(),
                },
            ))
            .await?;
        let proto::server_frame::Body::ListCapabilities(resp) = resp else {
            return Err(AppError::local(
                "io",
                "unexpected response to ListCapabilities",
            ));
        };
        let id = resp
            .capabilities
            .into_iter()
            .find(|c| c.grant_kind == grant_kind && !c.revoked)
            .map(|c| c.id)
            .ok_or_else(|| {
                AppError::local(
                    "missing_capability",
                    format!("session holds no {grant_kind} capability"),
                )
            })?;
        self.cap_cache.insert(grant_kind.to_string(), id.clone());
        Ok(id)
    }
}

/// The state dir a launcher (e.g. the tools/selfhost dev daemon) names for this
/// app. It counts where Settings holds no override, before the per-OS default;
/// unset, the shipped app's behaviour is unchanged.
fn named_state_dir() -> Option<PathBuf> {
    std::env::var_os("PROXENOS_STATE_DIR").map(PathBuf::from)
}

/// Whether this app, without an override in Settings, looks for its daemon in
/// the default state dir: the one the login item's bare `proxd` uses.
pub(crate) fn looks_in_default_dir() -> bool {
    proxenos_store::default_state_dir()
        .is_ok_and(|default| is_default_dir(named_state_dir().as_deref(), &default))
}

/// Whether the folder that a launcher named, if any, is the default one, under
/// any spelling. A folder that does not exist yet, as before the daemon's first
/// start, counts as written.
fn is_default_dir(named: Option<&Path>, default: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    named.is_none_or(|named| real(named) == real(default))
}

/// Whether a connect failed because nobody listens: no discovery file, no
/// socket, or a socket that a killed daemon left. The kinds are the same on
/// macOS and Linux. On macOS a daemon that hangs with a full queue of waiting
/// connections answers `ConnectionRefused` too, and cannot be told apart.
fn nobody_listens(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::NotFound | ErrorKind::ConnectionRefused)
}

/// The code of a failed connect: `not_running` where nobody listens, which the
/// Setup page reads, and `io` for every other failure.
fn connect_code(kind: Option<ErrorKind>) -> &'static str {
    if kind.is_some_and(nobody_listens) {
        "not_running"
    } else {
        "io"
    }
}

/// Resolve the daemon socket: explicit state dir if given, else the
/// `PROXENOS_STATE_DIR` env var, else the canonical per-OS default, then
/// the `socket-path` discovery file — byte-for-byte the test-client's
/// convention. On Windows the daemon listens on one pipe name, whatever its
/// state dir, and writes no discovery file.
///
/// Returns `(state_dir, socket_path)`; the session keeps the state dir for the
/// config-file surface. On Unix it is the connected daemon's own (the discovery
/// convention). On Windows nothing shows that the daemon which answers uses it, so
/// [`connected_state_dir`] looks.
pub(crate) fn resolve_state_and_socket(
    state_dir: Option<String>,
) -> Result<(PathBuf, PathBuf), AppError> {
    let state_dir = match state_dir.map(PathBuf::from).or_else(named_state_dir) {
        Some(dir) => dir,
        None => proxenos_store::default_state_dir()
            .map_err(|e| AppError::local("io", format!("resolve default state dir: {e}")))?,
    };
    #[cfg(unix)]
    let socket = {
        let discovery = state_dir.join("socket-path");
        let raw = std::fs::read_to_string(&discovery).map_err(|e| {
            AppError::local(
                connect_code(Some(e.kind())),
                format!(
                    "read discovery file {} (is the daemon running?): {e}",
                    discovery.display()
                ),
            )
        })?;
        PathBuf::from(raw.trim())
    };
    #[cfg(windows)]
    let socket = daemon_pipe()?;
    Ok((state_dir, socket))
}

/// The pipe that every daemon on this machine listens on.
#[cfg(windows)]
fn daemon_pipe() -> Result<PathBuf, AppError> {
    proxenos_ipc::host_pipe_name()
        .map(PathBuf::from)
        .map_err(|e| AppError::local("io", e.to_string()))
}

/// Open a connection to the daemon at `socket`: its Unix socket, or its pipe on
/// Windows, where a pipe is refused unless this account or LocalSystem serves it.
/// `connect_pipe` waits for a free instance without an end, so the wait gets one here.
pub(crate) async fn dial(socket: &Path) -> Result<Connection, IpcError> {
    #[cfg(unix)]
    return Connection::connect(socket).await;
    #[cfg(windows)]
    return tokio::time::timeout(
        std::time::Duration::from_secs(10),
        Connection::connect_pipe(&socket.to_string_lossy()),
    )
    .await
    .unwrap_or_else(|_| Err(IpcError::Io(ErrorKind::TimedOut.into())));
}

/// Connect, open a session, and INSTALL it into `slot`, closing whatever
/// it replaces. Split out of the `daemon_connect` command so the ordering
/// — the whole connect + handshake first, the swap only after it has
/// succeeded — is expressible in a test without a Tauri `State`.
///
/// **The order is the contract.** Taking the slot up front (the previous
/// shape) meant any failure past that point — a mistyped state-dir
/// override, a daemon that isn't running — DESTROYED the working session
/// the operator already had and left the Rust side session-less while the
/// frontend still held the old `connected: true`. Connect-then-swap keeps
/// a failed reconnect a no-op on the live session, which is the cause half
/// of the stale-connected defect (R38).
///
/// Idempotent-by-replacement still holds: at most one session is ever in
/// the slot, and the caller holds the lock across the whole operation, so
/// two concurrent connects cannot interleave.
async fn connect_into(
    slot: &mut Option<DaemonSession>,
    state_dir: Option<String>,
) -> Result<DaemonStatus, AppError> {
    let (state_dir, socket) = resolve_state_and_socket(state_dir)?;
    connect_at(slot, state_dir, socket).await
}

/// [`connect_into`] once the daemon's address is known.
async fn connect_at(
    slot: &mut Option<DaemonSession>,
    resolved_state_dir: PathBuf,
    socket_path: PathBuf,
) -> Result<DaemonStatus, AppError> {
    let conn = dial(&socket_path).await.map_err(|e| {
        let kind = match &e {
            IpcError::Io(source) => Some(source.kind()),
            _ => None,
        };
        AppError::local(
            connect_code(kind),
            format!("connect to daemon at {}: {e}", socket_path.display()),
        )
    })?;

    let mut session = DaemonSession {
        conn,
        next_request_id: 0,
        session_id: String::new(),
        user_handle: String::new(),
        capabilities_issued: 0,
        socket_path,
        state_dir: resolved_state_dir,
        daemon_version: String::new(),
        sandbox_unavailable_reason: None,
        cap_cache: HashMap::new(),
        transport_failure: None,
    };

    let open = session
        .round_trip(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "proxenos-app".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: String::new(),
            },
        ))
        .await?;
    let proto::server_frame::Body::OpenSession(open) = open else {
        return Err(AppError::local("io", "unexpected response to OpenSession"));
    };
    session.session_id = open.session_id;
    session.user_handle = open.user_handle;
    session.capabilities_issued = open.capabilities_issued;

    let ping = session
        .round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}))
        .await?;
    let proto::server_frame::Body::Ping(ping) = ping else {
        return Err(AppError::local("io", "unexpected response to Ping"));
    };
    session.daemon_version = ping.daemon_version;
    session.sandbox_unavailable_reason = ping.sandbox_unavailable_reason;

    let status = session.status();

    // The new session is live: swap it in, then close the one it replaced.
    // Best-effort — a daemon that has already gone away is not a failure of
    // the connect that just succeeded.
    if let Some(mut old) = slot.replace(session) {
        let _ = old
            .round_trip(proto::client_frame::Body::CloseSession(
                proto::CloseSessionRequest {},
            ))
            .await;
    }
    Ok(status)
}

/// Connect to the daemon, open a session, and report the resulting
/// status. Idempotent-by-replacement: an already-open session is
/// closed — but only once the replacement is live (see `connect_into`).
#[tauri::command]
pub async fn daemon_connect(
    state: tauri::State<'_, DaemonState>,
    state_dir: Option<String>,
) -> Result<DaemonStatus, AppError> {
    let mut slot = state.lock().await;
    connect_into(&mut slot, state_dir).await
}

/// Whether a daemon listens on the socket path that every daemon of this user
/// shares, whatever its state dir. A second one refuses to start beside it, and
/// one from before that refusal takes the path from the first (`future/0020`), so
/// the app starts none. An error
/// is no answer: the page then starts none either.
///
/// On Windows it is one pipe name for the machine, and a second daemon does not
/// get it.
#[tauri::command]
pub async fn daemon_socket_taken() -> Result<bool, AppError> {
    #[cfg(unix)]
    let socket = proxenos_ipc::default_socket_path(rustix::process::getuid().as_raw());
    #[cfg(windows)]
    let socket = daemon_pipe()?;
    someone_listens(&socket).await
}

/// Whether a pipe of this name is there. It is not opened: that would take one of
/// the daemon's instances.
#[cfg(windows)]
async fn someone_listens(pipe: &Path) -> Result<bool, AppError> {
    proxenos_ipc::pipe_exists(pipe).map_err(|e| {
        AppError::local(
            "io",
            format!("connect to daemon at {}: {e}", pipe.display()),
        )
    })
}

/// Whether anyone accepts a connection at `socket`.
#[cfg(unix)]
async fn someone_listens(socket: &Path) -> Result<bool, AppError> {
    match tokio::net::UnixStream::connect(socket).await {
        Ok(_) => Ok(true),
        Err(e) => refused_by_someone(e.kind()).ok_or_else(|| {
            AppError::local(
                "io",
                format!("connect to daemon at {}: {e}", socket.display()),
            )
        }),
    }
}

/// Whether a connect that failed says that somebody listens, `None` where it
/// does not say. `WouldBlock` is Linux's answer for a listener whose queue is
/// full.
#[cfg(unix)]
fn refused_by_someone(kind: ErrorKind) -> Option<bool> {
    if kind == ErrorKind::WouldBlock {
        return Some(true);
    }
    nobody_listens(kind).then_some(false)
}

/// Report the current connection state. Pings an open session so a
/// dead daemon reads as disconnected rather than stale-connected.
#[tauri::command]
pub async fn daemon_status(state: tauri::State<'_, DaemonState>) -> Result<DaemonStatus, AppError> {
    status_of(&state).await
}

/// `daemon_status`'s body, over the state itself so a test can drive it.
async fn status_of(state: &DaemonState) -> Result<DaemonStatus, AppError> {
    let mut slot = state.lock().await;
    let Some(session) = slot.as_mut() else {
        return Ok(DaemonStatus::disconnected());
    };
    let ping = session
        .round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}))
        .await;
    Ok(session.status_after(ping))
}

/// The CONNECTED daemon's state dir, for the commands that read or change files in
/// it. Disconnected is a refusal: editing an unknown daemon's file would be a lie.
pub(crate) async fn connected_state_dir(state: &DaemonState) -> Result<PathBuf, AppError> {
    Ok(connected_state_dir_and_version(state).await?.0)
}

/// [`connected_state_dir`] and the version of the daemon whose dir it is, from one
/// look at the session.
///
/// On Windows every daemon listens on the one pipe, so the dir may be another one's.
/// A running proxd holds its own dir's lock, from before it listens until it ends. So
/// the daemon is pinged, and then the dir is given out only if its lock is held. The
/// ping comes first because the look can make a proxd that starts there refuse: one
/// that answers has its lock already. A join or leave holds the lock of its dir too,
/// and is not told apart.
pub(crate) async fn connected_state_dir_and_version(
    state: &DaemonState,
) -> Result<(PathBuf, String), AppError> {
    let mut slot = state.lock().await;
    let Some(session) = slot.as_mut() else {
        return Err(AppError::local("disconnected", "not connected to a daemon"));
    };
    #[cfg(windows)]
    answers_in_time(session).await?;
    let (dir, version) = (session.state_dir.clone(), session.daemon_version.clone());
    // The look may wait for a network drive: never while other commands wait for the slot.
    drop(slot);
    #[cfg(windows)]
    let dir = used_by_a_daemon(dir).await?;
    Ok((dir, version))
}

/// Whether the daemon answers a ping. Past the limit the connection is marked failed,
/// as [`status_within`] does and for its reason: the late reply would be read as the
/// next command's. No answer is `io`, also where the daemon says that it shuts down:
/// its code for that is [`used_by_a_daemon`]'s refusal's.
#[cfg(windows)]
async fn answers_in_time(session: &mut DaemonSession) -> Result<(), AppError> {
    let ping = session.round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}));
    match tokio::time::timeout(std::time::Duration::from_secs(10), ping).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(AppError::local("io", e.message)),
        Err(_) => {
            session
                .transport_failure
                .get_or_insert_with(|| "no answer to a ping within 10 s".into());
            Err(AppError::local(
                "io",
                "The daemon did not answer within 10 seconds, so the app closed the connection. \
                 It did not read or change the settings or the key. Restart the daemon, then \
                 reconnect.",
            ))
        }
    }
}

/// The code of [`used_by_a_daemon`]'s refusals.
pub(crate) const NOT_ITS_STATE_DIR: &str = "unavailable";

/// `dir`, if a daemon uses it; the refusal's words otherwise.
#[cfg(windows)]
async fn used_by_a_daemon(dir: PathBuf) -> Result<PathBuf, AppError> {
    use proxenos_store::{StateLock, StoreError};
    let (dir, held) = tauri::async_runtime::spawn_blocking(move || {
        let held = StateLock::is_held(&dir);
        (dir, held)
    })
    .await
    .map_err(|e| AppError::local("io", format!("the look at the state directory: {e}")))?;
    let at = dir.display();
    let refusal = match held {
        Ok(true) => return Ok(dir),
        Ok(false) => format!(
            "The connected daemon does not use the state directory {at}, so the app did not read \
             or change the settings or the key there. In Settings, enter the state directory that \
             the daemon uses, then reconnect."
        ),
        Err(e) => {
            let reason = match e {
                StoreError::Io(e) => e.to_string(),
                other => other.to_string(),
            };
            format!(
                "The app could not check whether the connected daemon uses the state directory \
                 {at}: {reason}. It did not read or change the settings or the key there."
            )
        }
    };
    Err(AppError::local(NOT_ITS_STATE_DIR, refusal))
}

/// Which daemon a session is on. The socket alone does not say: every daemon
/// of one user listens on the same default path, whatever its state dir.
#[derive(Debug)]
pub(crate) struct ConnectedAt {
    pub(crate) state_dir: PathBuf,
    pub(crate) socket: PathBuf,
}

/// Which daemon the open session is on. No ping.
#[cfg_attr(windows, allow(dead_code))] // read by the refresh, which Windows has not yet
pub(crate) async fn connected_at(state: &DaemonState) -> Option<ConnectedAt> {
    state.lock().await.as_ref().map(DaemonSession::at)
}

/// Why [`status_within`] gave up. The two leave the session in different
/// states, so the caller's refusal can say what to do next.
#[derive(Debug)]
pub(crate) enum StatusWaitExpired {
    /// Another command held the session slot past the slot wait's bound (a
    /// slot handed over late counts only when it holds a session). No ping
    /// went out and the session is untouched.
    SlotBusy,
    /// The daemon did not answer the ping in time. The session is marked
    /// failed and drops when the slot is released.
    NoAnswer,
}

/// [`status_of`] for a caller that holds something other commands need
/// while it waits — a daemon refresh holds its operation lock, which
/// Restart, the way out of a hung daemon, also takes. Both waits are bounded,
/// and the slot wait cannot spend the ping's time: with one deadline for
/// both, a slot freed just before it let the ping go out with almost nothing
/// left, and the cut-off ping dropped a healthy session.
///
/// The slot wait ends `slot_wait` after the call, and past that no ping goes
/// out, also when the lock is handed over late (tokio's `Timeout` polls the
/// lock before its timer). Refusing there leaves the session alone. A slot
/// handed over empty reports disconnected, late or not. The ping
/// ends `total` after the call: more than `total - slot_wait` after it is
/// sent, and all of `total` when the slot was free. A ping cut off there
/// marks the connection failed, so the slot drops the session on release:
/// `round_trip` does not match replies to request ids, and with the ping
/// sent and its reply unread the next command would read this reply as its
/// own.
///
/// Beside the status: which daemon answered, read under the same hold.
pub(crate) async fn status_within(
    state: &DaemonState,
    slot_wait: std::time::Duration,
    total: std::time::Duration,
) -> Result<(DaemonStatus, Option<ConnectedAt>), StatusWaitExpired> {
    let start = tokio::time::Instant::now();
    let slot_end = start + slot_wait;
    let mut slot = tokio::time::timeout_at(slot_end, state.lock())
        .await
        .map_err(|_| StatusWaitExpired::SlotBusy)?;
    // An empty slot reads as disconnected however late it was handed over:
    // no ping goes out either way, and calling it busy would send the retry
    // to meet the same empty slot under another reason.
    let Some(session) = slot.as_mut() else {
        return Ok((DaemonStatus::disconnected(), None));
    };
    if tokio::time::Instant::now() >= slot_end {
        return Err(StatusWaitExpired::SlotBusy);
    }
    match tokio::time::timeout_at(
        start + total,
        session.round_trip(proto::client_frame::Body::Ping(proto::PingRequest {})),
    )
    .await
    {
        Ok(ping) => Ok((session.status_after(ping), Some(session.at()))),
        Err(_) => {
            session.transport_failure.get_or_insert_with(|| {
                format!("no answer to a status ping within {total:?} of the check")
            });
            Err(StatusWaitExpired::NoAnswer)
        }
    }
}

/// List the session's capabilities (scope `"session"`) — the
/// capability-discovery surface: what THIS session holds, straight
/// from the daemon's `ListCapabilities`.
#[tauri::command]
pub async fn daemon_capabilities(
    state: tauri::State<'_, DaemonState>,
) -> Result<Vec<SessionCapability>, AppError> {
    let mut slot = state.lock().await;
    let Some(session) = slot.as_mut() else {
        return Err(AppError::local("disconnected", "not connected to a daemon"));
    };
    let resp = session
        .round_trip(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".into(),
            },
        ))
        .await?;
    let proto::server_frame::Body::ListCapabilities(resp) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to ListCapabilities",
        ));
    };
    Ok(resp
        .capabilities
        .into_iter()
        .map(|c| SessionCapability {
            id: c.id,
            grant_kind: c.grant_kind,
            binding: c.binding,
            label: c.label,
            issued_at: c.issued_at,
            expires_at: c.expires_at,
            revoked: c.revoked,
        })
        .collect())
}

/// Close the session (if any) and report the disconnected status.
#[tauri::command]
pub async fn daemon_disconnect(
    state: tauri::State<'_, DaemonState>,
) -> Result<DaemonStatus, AppError> {
    let mut slot = state.lock().await;
    if let Some(mut session) = slot.take() {
        let _ = session
            .round_trip(proto::client_frame::Body::CloseSession(
                proto::CloseSessionRequest {},
            ))
            .await;
    }
    Ok(DaemonStatus::disconnected())
}

#[cfg(test)]
impl DaemonSession {
    /// A session over an already-connected `conn` to a test's own stub peer
    /// (this module's `live_session_stub`, `recipes`' registry stub).
    pub(crate) fn over_stub(
        conn: Connection,
        session_id: &str,
        socket_path: PathBuf,
        state_dir: PathBuf,
    ) -> Self {
        DaemonSession {
            conn,
            next_request_id: 0,
            session_id: session_id.to_string(),
            user_handle: "stub".into(),
            capabilities_issued: 7,
            socket_path,
            state_dir,
            daemon_version: "0.0.0-stub".into(),
            sandbox_unavailable_reason: None,
            cap_cache: HashMap::new(),
            transport_failure: None,
        }
    }

    /// Stand in for a daemon reporting `version` at connect.
    pub(crate) fn with_daemon_version(mut self, version: &str) -> Self {
        self.daemon_version = version.to_string();
        self
    }
}

/// An address in `dir` that nobody listens at: a socket's path, or on Windows a pipe
/// name of its own, never the daemon's.
#[cfg(test)]
pub(crate) fn stub_address(dir: &Path) -> PathBuf {
    #[cfg(unix)]
    return dir.join("stub.sock");
    #[cfg(windows)]
    {
        // A pipe is in no folder: the temp dir's own name makes this one unique.
        let own = dir.file_name().unwrap().to_string_lossy();
        PathBuf::from(format!(r"\\.\pipe\proxenos-app-test-{own}"))
    }
}

/// A test's stand-in for the daemon, listening at `dir`'s [`stub_address`].
#[cfg(test)]
pub(crate) async fn stub_listener(dir: &Path) -> (proxenos_ipc::Listener, PathBuf) {
    let address = stub_address(dir);
    #[cfg(unix)]
    let bound = proxenos_ipc::Listener::bind(address.clone(), dir.join("socket-path")).await;
    #[cfg(windows)]
    let bound = proxenos_ipc::Listener::bind_pipe(&address);
    (bound.unwrap(), address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)] // Windows has no discovery file.
    #[test]
    fn missing_discovery_file_means_not_running_and_names_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_state_and_socket(Some(dir.path().display().to_string())).unwrap_err();
        assert_eq!(err.code, "not_running");
        assert!(err.message.contains("socket-path"));
        assert!(err.message.contains("is the daemon running?"));
    }

    #[cfg(unix)] // Windows has no discovery file.
    #[test]
    fn discovery_file_contents_are_trimmed_and_the_state_dir_echoes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("socket-path"), "/tmp/proxd.sock\n").unwrap();
        let (state_dir, path) =
            resolve_state_and_socket(Some(dir.path().display().to_string())).unwrap();
        assert_eq!(path, PathBuf::from("/tmp/proxd.sock"));
        // The override dir round-trips: the session's config-file surface
        // targets the daemon actually connected to, never the default dir.
        assert_eq!(state_dir, dir.path());
    }

    /// The code that a connect fails with when the discovery file in `dir`
    /// names `socket`.
    #[cfg(unix)]
    async fn connect_code_at(dir: &Path, socket: &Path) -> String {
        std::fs::write(dir.join("socket-path"), socket.display().to_string()).unwrap();
        connect_into(&mut None, Some(dir.display().to_string()))
            .await
            .unwrap_err()
            .code
    }

    /// Setup offers to start a daemon only where nobody listens.
    #[cfg(unix)] // The discovery file, and the file that a killed daemon leaves.
    #[tokio::test]
    async fn a_connect_says_not_running_only_where_nobody_listens() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let none = connect_code_at(dir.path(), &at("none")).await;
        assert_eq!(none, "not_running");
        // What a killed daemon leaves: the socket's file, and nobody behind it.
        drop(std::os::unix::net::UnixListener::bind(at("left")).unwrap());
        let left = connect_code_at(dir.path(), &at("left")).await;
        assert_eq!(left, "not_running");
        // A folder in the discovery file's place: it is there, but unreadable.
        let odd = tempfile::tempdir().unwrap();
        std::fs::create_dir(odd.path().join("socket-path")).unwrap();
        let err = resolve_state_and_socket(Some(odd.path().display().to_string())).unwrap_err();
        assert_eq!(err.code, "io");
    }

    #[test]
    fn a_socket_without_permission_is_not_nobody() {
        assert_eq!(connect_code(Some(ErrorKind::PermissionDenied)), "io");
        assert_eq!(connect_code(None), "io");
    }

    /// Connect to `address`, the [`stub_address`] of `dir`: through the discovery file
    /// in `dir` that names it, or on Windows, which has none, directly.
    async fn connect_to_stub(
        slot: &mut Option<DaemonSession>,
        dir: &Path,
        address: PathBuf,
    ) -> Result<DaemonStatus, AppError> {
        if cfg!(unix) {
            return connect_into(slot, Some(dir.display().to_string())).await;
        }
        connect_at(slot, dir.to_path_buf(), address).await
    }

    /// A daemon that runs and ends the connection before a session is open.
    #[tokio::test]
    async fn a_daemon_that_refuses_the_session_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let (listener, socket) = stub_listener(dir.path()).await;
        tokio::spawn(async move {
            let _ = listener.accept().await;
        });
        let refused = connect_to_stub(&mut None, dir.path(), socket).await;
        let error = refused.unwrap_err();
        assert_eq!(error.code, "io");
        // A dial that failed has the same code.
        let message = error.message;
        assert!(!message.starts_with("connect to daemon at"), "{message}");
    }

    /// Windows: the one pipe that every daemon listens on, whatever the state dir.
    #[cfg(windows)]
    #[test]
    fn every_state_dir_leads_to_the_daemons_pipe() {
        let dir = tempfile::tempdir().unwrap();
        let named = resolve_state_and_socket(Some(dir.path().display().to_string())).unwrap();
        let pipe = PathBuf::from(r"\\.\pipe\proxenos");
        assert_eq!(named, (dir.path().to_path_buf(), pipe));
    }

    /// Windows: no pipe is "not running", and a daemon's pipe is seen, takes a
    /// session, and is gone with the daemon.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_daemon_is_found_by_its_pipe() {
        use proto::client_frame::Body as Ask;
        use proto::server_frame::Body as Answer;
        let dir = tempfile::tempdir().unwrap();
        let pipe = stub_address(dir.path());
        assert!(!someone_listens(&pipe).await.unwrap(), "no pipe");
        let none = connect_at(&mut None, dir.path().to_path_buf(), pipe.clone()).await;
        assert_eq!(none.unwrap_err().code, "not_running");

        let (listener, pipe) = stub_listener(dir.path()).await;
        assert!(someone_listens(&pipe).await.unwrap(), "a daemon listens");
        let daemon = tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                let body = match frame.body {
                    Some(Ask::OpenSession(_)) => {
                        Answer::OpenSession(proto::OpenSessionResponse::default())
                    }
                    _ => Answer::Ping(proto::PingResponse {
                        daemon_version: "0.0.0-stub".into(),
                        sandbox_unavailable_reason: None,
                    }),
                };
                let answer = proto::ServerFrame {
                    request_id: frame.request_id,
                    body: Some(body),
                };
                let _ = conn.send(&answer).await;
            }
        });
        let state = DaemonState::default();
        let status = connect_at(
            &mut *state.lock().await,
            dir.path().to_path_buf(),
            pipe.clone(),
        )
        .await
        .unwrap();
        assert!(status.connected);
        assert_eq!(status.daemon_version.as_deref(), Some("0.0.0-stub"));

        daemon.abort();
        let _ = daemon.await;
        assert!(!status_of(&state).await.unwrap().connected);
        // A dropped pipe closes only once the I/O driver has seen its cancelled read.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while someone_listens(&pipe).await.unwrap() {
            assert!(tokio::time::Instant::now() < deadline, "the daemon ended");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    /// Windows: the state dir is given out only while a proxd holds its lock. The
    /// refusal changes nothing in the dir, and a proxd can start there right after it.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_state_dir_that_no_daemon_uses_is_not_given_out() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().to_path_buf();
        let state = DaemonState::default();
        let pong = proto::server_frame::Body::Ping(proto::PingResponse::default());
        *state.lock().await = Some(answering_stub(&dir, "live-session", Some(pong)).await);

        let not_its_dir = format!(
            "The connected daemon does not use the state directory {}, so the app did not read or \
             change the settings or the key there. In Settings, enter the state directory that the \
             daemon uses, then reconnect.",
            dir.display()
        );
        let refused = connected_state_dir(&state).await.unwrap_err();
        assert_eq!(refused.code, NOT_ITS_STATE_DIR);
        assert_eq!(refused.message, not_its_dir);
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());

        let lock = proxenos_store::StateLock::acquire(&dir).expect("a proxd can start here");
        assert_eq!(
            connected_state_dir_and_version(&state).await.unwrap(),
            (dir.clone(), "0.0.0-stub".to_string())
        );
        drop(lock);
        let refused = connected_state_dir(&state).await.unwrap_err();
        assert_eq!(refused.message, not_its_dir);

        // A lock that cannot be looked at is neither answer.
        std::fs::remove_file(dir.join("daemon.lock")).unwrap();
        std::fs::create_dir(dir.join("daemon.lock")).unwrap();
        let refused = connected_state_dir(&state).await.unwrap_err();
        assert_eq!(refused.code, NOT_ITS_STATE_DIR);
        let (start, end) = (
            format!(
                "The app could not check whether the connected daemon uses the state directory {}: ",
                dir.display()
            ),
            ". It did not read or change the settings or the key there.",
        );
        let reason = refused
            .message
            .strip_prefix(&start)
            .and_then(|rest| rest.strip_suffix(end));
        assert!(
            reason.is_some_and(|r| r.contains("os error")),
            "{}",
            refused.message
        );
        assert!(state.lock().await.is_some(), "the session stays");
    }

    /// Windows: a daemon that is gone is a lost connection, and its dir is not looked
    /// at: the look could make a proxd that starts there refuse.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_state_dir_of_a_daemon_that_is_gone_is_not_looked_at() {
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(live_session_stub(home.path(), "dead-session").await);
        // A look would find no lock here and say so.
        let lost = connected_state_dir(&state).await.unwrap_err();
        assert_eq!(lost.code, "io", "{}", lost.message);
        assert!(state.lock().await.is_none(), "the dead session is dropped");
    }

    /// Windows: a daemon that shuts down is a lost connection, not a wrong directory,
    /// though its notice has the refusal's code.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_daemon_that_shuts_down_is_no_wrong_state_dir() {
        let home = tempfile::tempdir().unwrap();
        let (listener, socket) = stub_listener(home.path()).await;
        tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            let _ = conn.recv::<proto::ClientFrame>().await;
            let notice = proto::Error {
                code: "unavailable".into(),
                message: "shutting down".into(),
            };
            let _ = conn
                .send(&proto::ServerFrame {
                    request_id: 0,
                    body: Some(proto::server_frame::Body::Error(notice)),
                })
                .await;
            // Stays until the app lets go, so that the notice is read.
            let _ = conn.recv::<proto::ClientFrame>().await;
        });
        let conn = dial(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(DaemonSession::over_stub(
            conn,
            "ending-session",
            socket,
            home.path().to_path_buf(),
        ));
        let lost = connected_state_dir(&state).await.unwrap_err();
        assert_eq!(lost.code, "io", "{}", lost.message);
        assert_eq!(lost.message, "shutting down");
        assert!(state.lock().await.is_none(), "the session is dropped");
    }

    /// Windows: a daemon that takes the connection and never answers does not hold the
    /// command, or the slot, for good.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_daemon_that_never_answers_is_given_up() {
        let home = tempfile::tempdir().unwrap();
        let (listener, socket) = stub_listener(home.path()).await;
        let conn = dial(&socket).await.unwrap();
        let (_peer, _silent) = listener.accept().await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(DaemonSession::over_stub(
            conn,
            "hung-session",
            socket,
            home.path().to_path_buf(),
        ));
        // Only now: a paused clock could run `dial`'s own limit out.
        tokio::time::pause();
        let start = tokio::time::Instant::now();
        // Without the limit this would wait for good: a minute ends the test instead.
        let minute = std::time::Duration::from_secs(60);
        let gave_up = tokio::time::timeout(minute, connected_state_dir(&state))
            .await
            .expect("the ping has a limit");
        let error = gave_up.unwrap_err();
        assert_eq!(error.code, "io", "{}", error.message);
        assert_eq!(
            error.message,
            "The daemon did not answer within 10 seconds, so the app closed the connection. It \
             did not read or change the settings or the key. Restart the daemon, then reconnect."
        );
        assert!(start.elapsed() >= std::time::Duration::from_secs(10));
        let slot = state.session.try_lock().expect("the slot is free");
        assert!(slot.is_none(), "the session is dropped");
    }

    /// The one instance of this daemon's pipe is taken, and it accepts nobody: a
    /// second dial gives up instead of holding the session slot for good.
    #[cfg(windows)]
    #[tokio::test(start_paused = true)]
    async fn a_dial_gives_up_where_no_pipe_instance_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let (_listener, pipe) = stub_listener(dir.path()).await;
        let _first = dial(&pipe).await.unwrap();
        let start = tokio::time::Instant::now();
        let error = dial(&pipe).await.err().expect("no instance is free");
        assert!(
            matches!(&error, IpcError::Io(e) if e.kind() == ErrorKind::TimedOut),
            "{error}"
        );
        assert!(start.elapsed() >= std::time::Duration::from_secs(10));
    }

    /// The guard before the login item is turned on: a real socket.
    #[cfg(unix)] // The file that a killed daemon leaves; a pipe leaves nothing.
    #[tokio::test]
    async fn a_listening_daemon_holds_the_shared_socket_path() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("shared.sock");
        assert!(!someone_listens(&socket).await.unwrap(), "no socket");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        assert!(someone_listens(&socket).await.unwrap(), "a daemon listens");
        drop(listener);
        assert!(
            !someone_listens(&socket).await.unwrap(),
            "a killed daemon's socket"
        );
    }

    /// No start on an error that does not say whether somebody listens.
    #[cfg(unix)] // What connect(2) answers; Windows asks for the pipe's name.
    #[tokio::test]
    async fn a_shared_socket_that_cannot_be_asked_is_not_free() {
        assert_eq!(refused_by_someone(ErrorKind::WouldBlock), Some(true));
        for nobody in [ErrorKind::NotFound, ErrorKind::ConnectionRefused] {
            assert_eq!(refused_by_someone(nobody), Some(false));
        }
        assert_eq!(refused_by_someone(ErrorKind::PermissionDenied), None);
        // Longer than a socket's path may be: refused before anyone is asked.
        let long = PathBuf::from(format!("/{}", "x".repeat(200)));
        let err = someone_listens(&long).await.unwrap_err();
        assert_eq!(err.code, "io");
        assert!(err.message.contains("connect to daemon at"));
    }

    #[test]
    fn a_folder_is_the_default_one_under_any_spelling() {
        let home = tempfile::tempdir().unwrap();
        let default = home.path().join("state");
        assert!(is_default_dir(None, &default), "no folder is named");
        // Before the daemon's first start the folder is not there.
        assert!(is_default_dir(Some(&default), &default));
        std::fs::create_dir(&default).unwrap();
        // Not `state/.`: that compares equal to `state` without being resolved.
        let spelled = default.join("..").join("state");
        assert!(is_default_dir(Some(&spelled), &default));
        // On Windows a link needs a right that a person's account does not have.
        #[cfg(unix)]
        {
            let link = home.path().join("link");
            std::os::unix::fs::symlink(&default, &link).unwrap();
            assert!(is_default_dir(Some(&link), &default));
        }
        assert!(!is_default_dir(Some(home.path()), &default));
        let missing = home.path().join("not-there");
        assert!(!is_default_dir(Some(&missing), &default));
    }

    /// A `DaemonSession` standing in for a live one: a real `Connection` to a
    /// [`stub_listener`]. [`dial`] is handshake-free, so this is a genuine
    /// session object — enough to prove whether the slot still holds it, which
    /// is all these tests ask.
    ///
    /// The stub peer accepts and immediately drops its end, so a round trip
    /// against this session fails fast on EOF rather than blocking. That
    /// matters for the discriminate proof: under the PRE-FIX ordering these
    /// tests reach `CloseSession` on the session they were meant to preserve,
    /// and `round_trip` has no deadline — a stub that stayed silent would turn
    /// the regression into a 6-minute nextest hang instead of a failed assert.
    async fn live_session_stub(dir: &std::path::Path, id: &str) -> DaemonSession {
        let (listener, socket) = stub_listener(dir).await;
        tokio::spawn(async move {
            let _ = listener.accept().await;
        });
        let conn = dial(&socket).await.unwrap();
        DaemonSession::over_stub(conn, id, socket, dir.to_path_buf())
    }

    /// R38's cause. A reconnect that fails to RESOLVE its target must leave
    /// the working session exactly where it was — the operator loses nothing
    /// by mistyping a state-dir override, and the Rust slot never diverges
    /// from what the frontend was told.
    #[cfg(unix)] // On Windows there is no discovery file to miss.
    #[tokio::test]
    async fn a_connect_that_cannot_resolve_leaves_the_live_session_in_place() {
        let home = tempfile::tempdir().unwrap();
        let mut slot = Some(live_session_stub(home.path(), "live-session").await);

        // A state dir with no `socket-path` discovery file — the exact repro:
        // a typo'd override in Settings, then "Apply & reconnect".
        let bad = tempfile::tempdir().unwrap();
        let err = connect_into(&mut slot, Some(bad.path().display().to_string()))
            .await
            .unwrap_err();
        assert_eq!(err.code, "not_running");
        assert!(err.message.contains("socket-path"));

        assert_eq!(
            slot.as_ref().map(|s| s.session_id.as_str()),
            Some("live-session"),
            "a failed connect must not destroy the session it was replacing"
        );
    }

    /// The same guarantee one step later: the address is known, but nothing is
    /// listening there. The dial fails and the live session must still be there.
    #[tokio::test]
    async fn a_connect_that_cannot_dial_leaves_the_live_session_in_place() {
        let home = tempfile::tempdir().unwrap();
        let mut slot = Some(live_session_stub(home.path(), "live-session").await);

        let bad = tempfile::tempdir().unwrap();
        let dead = stub_address(bad.path());
        #[cfg(unix)]
        std::fs::write(bad.path().join("socket-path"), dead.display().to_string()).unwrap();

        let err = connect_to_stub(&mut slot, bad.path(), dead)
            .await
            .unwrap_err();
        assert_eq!(err.code, "not_running");
        assert!(err.message.contains("connect to daemon at"));

        assert_eq!(
            slot.as_ref().map(|s| s.session_id.as_str()),
            Some("live-session"),
            "a failed dial must not destroy the session it was replacing"
        );
    }

    /// A stub peer that answers every request with `body` and stays up: the
    /// daemon is alive, only its answer is odd (or a refusal).
    async fn answering_stub(
        dir: &std::path::Path,
        id: &str,
        body: Option<proto::server_frame::Body>,
    ) -> DaemonSession {
        let (listener, socket) = stub_listener(dir).await;
        tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                let _ = conn
                    .send(&proto::ServerFrame {
                        request_id: frame.request_id,
                        body: body.clone(),
                    })
                    .await;
            }
        });
        let conn = dial(&socket).await.unwrap();
        DaemonSession::over_stub(conn, id, socket, dir.to_path_buf())
    }

    /// Why no sandbox can start comes with the connect, and a later status still has
    /// it; a daemon that gives no reason leaves none.
    #[tokio::test]
    async fn the_status_says_why_no_sandbox_can_start() {
        use proto::client_frame::Body as Ask;
        use proto::server_frame::Body as Answer;
        for reason in [None, Some("no /dev/kvm".to_string())] {
            let home = tempfile::tempdir().unwrap();
            let (listener, address) = stub_listener(home.path()).await;
            let said = reason.clone();
            tokio::spawn(async move {
                let (_peer, mut conn) = listener.accept().await.unwrap();
                while let Ok(Some(frame)) = conn.recv::<proto::ClientFrame>().await {
                    let body = match frame.body {
                        Some(Ask::OpenSession(_)) => {
                            Answer::OpenSession(proto::OpenSessionResponse::default())
                        }
                        _ => Answer::Ping(proto::PingResponse {
                            daemon_version: "0.0.0-stub".into(),
                            sandbox_unavailable_reason: said.clone(),
                        }),
                    };
                    let answer = proto::ServerFrame {
                        request_id: frame.request_id,
                        body: Some(body),
                    };
                    let _ = conn.send(&answer).await;
                }
            });
            let state = DaemonState::default();
            let at_connect = connect_to_stub(&mut *state.lock().await, home.path(), address)
                .await
                .unwrap();
            let later = status_of(&state).await.unwrap();
            assert!(later.connected);
            assert_eq!(at_connect.sandbox_unavailable_reason, reason);
            assert_eq!(later.sandbox_unavailable_reason, reason);
        }
    }

    async fn ping(state: &DaemonState) -> AppError {
        let mut slot = state.lock().await;
        let session = slot.as_mut().expect("a session in the slot");
        session
            .round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}))
            .await
            .unwrap_err()
    }

    /// future/0197's cause: a command whose round trip finds the daemon gone
    /// used to return the error and keep the dead session, so every later
    /// command failed with a broken pipe while the sidebar read "connected".
    /// Releasing the slot now drops it.
    #[tokio::test]
    async fn a_dead_daemon_connection_leaves_the_slot_empty() {
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(live_session_stub(home.path(), "dead-session").await);

        let err = ping(&state).await;
        assert_eq!(err.code, "io");

        assert!(
            state.lock().await.is_none(),
            "a session whose connection died must not outlive the slot hold"
        );
    }

    /// The trap the fix must not fall into: a daemon that is alive but sends
    /// an odd frame keeps its session (and its cached capabilities).
    #[tokio::test]
    async fn a_protocol_oddity_keeps_the_live_session() {
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(answering_stub(home.path(), "live-session", None).await);

        let err = ping(&state).await;
        assert_eq!(err.message, "empty server frame");

        assert_eq!(
            state.lock().await.as_ref().map(|s| s.session_id.as_str()),
            Some("live-session"),
            "an empty frame is not transport death"
        );
        // And the session still works: the next round trip reaches the peer.
        assert_eq!(ping(&state).await.message, "empty server frame");
    }

    /// Likewise a wire error code: the daemon answered, so the session lives.
    #[tokio::test]
    async fn a_wire_error_keeps_the_live_session() {
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        let refusal = proto::server_frame::Body::Error(proto::Error {
            code: "permission_denied".into(),
            message: "no".into(),
        });
        *state.lock().await =
            Some(answering_stub(home.path(), "live-session", Some(refusal)).await);

        assert_eq!(ping(&state).await.code, "permission_denied");

        assert_eq!(
            state.lock().await.as_ref().map(|s| s.session_id.as_str()),
            Some("live-session"),
            "a wire error code is not transport death"
        );
    }

    /// The event name is the one string the two halves share by hand (the
    /// payload is a bare session id); a drift would silently leave the
    /// sidebar reading "connected" again.
    #[test]
    fn the_frontend_listens_for_the_session_dropped_event() {
        let ts = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/daemon.svelte.ts"),
        )
        .unwrap();
        assert!(
            ts.contains(&format!(
                "const SESSION_DROPPED_EVENT = \"{SESSION_DROPPED_EVENT}\";"
            )),
            "daemon.svelte.ts must name the event daemon.rs emits"
        );
    }

    /// A `MakeWriter` into a shared buffer, so a test can read what the
    /// subscriber wrote.
    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Captured {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    /// Route this thread's WARNs through the app's own subscriber
    /// (`crate::log_subscriber`, the one `run` installs) into a buffer.
    /// `tokio::test` is current-thread, so the thread-local default covers
    /// every await; hold the guard for the test's length.
    fn capture_warns() -> (Captured, tracing::subscriber::DefaultGuard) {
        let out = Captured::default();
        let writer = out.clone();
        let guard = tracing::subscriber::set_default(crate::log_subscriber(
            move || writer.clone(),
            tracing_subscriber::EnvFilter::new("warn"),
        ));
        (out, guard)
    }

    /// future/0197 option 3: the drop leaves exactly one WARN naming the
    /// socket — and a session kept alive by a protocol oddity leaves none.
    #[tokio::test]
    async fn dropping_a_dead_session_logs_one_warn() {
        let (out, _default) = capture_warns();

        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(answering_stub(home.path(), "live-session", None).await);
        ping(&state).await;
        drop(state.lock().await);
        assert_eq!(out.text(), "", "a kept session logs nothing");

        let dead_home = tempfile::tempdir().unwrap();
        *state.lock().await = Some(live_session_stub(dead_home.path(), "dead-session").await);
        ping(&state).await;
        drop(state.lock().await);

        let text = out.text();
        let warns: Vec<&str> = text.lines().filter(|l| l.contains("WARN")).collect();
        assert_eq!(warns.len(), 1, "exactly one WARN per drop: {text}");
        assert!(warns[0].contains("daemon connection lost"), "{text}");
        assert!(
            warns[0].contains(&stub_address(dead_home.path()).display().to_string()),
            "the WARN names the socket: {text}"
        );
    }

    /// The status ping goes through the same guard: a dead connection reads
    /// disconnected AND the slot drops it there (where the WARN and the event
    /// live) — the ping no longer clears the slot behind the guard's back.
    #[tokio::test]
    async fn a_status_ping_to_a_dead_daemon_drops_through_the_guard() {
        let (out, _default) = capture_warns();
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(live_session_stub(home.path(), "dead-session").await);

        let status = status_of(&state).await.unwrap();
        assert!(!status.connected);
        assert!(state.lock().await.is_none());
        assert_eq!(
            out.text().matches("daemon connection lost").count(),
            1,
            "the ping's drop is logged like any other: {}",
            out.text()
        );
    }

    /// ...and a ping a live daemon answers oddly keeps the session AND reports
    /// it connected. An error here would read as disconnected in the
    /// frontend (`transition`'s catch, which hides the jobs) while the slot
    /// kept the session and its job watchers kept polling it.
    #[tokio::test]
    async fn a_status_ping_answered_oddly_keeps_the_live_session() {
        let (out, _default) = capture_warns();
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(answering_stub(home.path(), "live-session", None).await);

        let status = status_of(&state)
            .await
            .expect("an odd answer from a live daemon is not a failed status read");
        assert!(
            status.connected,
            "the frontend must keep showing the kept session"
        );
        assert_eq!(status.session_id.as_deref(), Some("live-session"));
        assert_eq!(
            state.lock().await.as_ref().map(|s| s.session_id.as_str()),
            Some("live-session"),
        );
        assert!(
            out.text().contains("daemon answered the status ping oddly"),
            "{}",
            out.text()
        );
    }

    /// The WARN names the FIRST transport error of a hold — the cause — not a
    /// later echo of it: a peer that reads one request and closes fails the
    /// first round trip on the close and the second on a broken pipe.
    #[tokio::test]
    async fn the_drop_names_the_first_transport_error() {
        let (out, _default) = capture_warns();
        let home = tempfile::tempdir().unwrap();
        let (listener, socket) = stub_listener(home.path()).await;
        let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            let _ = conn.recv::<proto::ClientFrame>().await;
            drop(conn);
            let _ = closed_tx.send(());
        });
        let conn = dial(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(DaemonSession::over_stub(
            conn,
            "closing",
            socket,
            home.path().to_path_buf(),
        ));

        {
            let mut slot = state.lock().await;
            let session = slot.as_mut().unwrap();
            let first = session
                .round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}))
                .await
                .unwrap_err();
            assert_eq!(first.message, "daemon closed the connection");
            closed_rx.await.unwrap();
            let second = session
                .round_trip(proto::client_frame::Body::Ping(proto::PingRequest {}))
                .await
                .unwrap_err();
            assert_ne!(
                second.message, first.message,
                "the test needs two distinct errors"
            );
        }

        let text = out.text();
        assert_eq!(text.matches("daemon connection lost").count(), 1, "{text}");
        assert!(
            text.contains(r#"error="daemon closed the connection""#),
            "the WARN names the first error: {text}"
        );
    }

    /// The production subscriber writes plain text — no ANSI escapes in a
    /// redirected stderr — and the line reads exactly as future/0197's
    /// Resolution quotes it.
    #[tokio::test]
    async fn the_app_log_line_is_plain_text() {
        let (out, _default) = capture_warns();
        let home = tempfile::tempdir().unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(live_session_stub(home.path(), "dead-session").await);
        ping(&state).await;
        drop(state.lock().await);

        let text = out.text();
        assert!(!text.contains('\x1b'), "no ANSI escapes: {text:?}");
        assert!(
            text.contains(
                " WARN proxenos_app::daemon: daemon connection lost; dropping the session \
                 (Connect opens a new one) socket="
            ),
            "{text}"
        );
    }

    /// An oversized length prefix is NOT a recoverable oddity: the codec
    /// refuses the header without consuming the body and ends the stream, so
    /// the session is dead from that first error and drops then — not one
    /// command later on a false "daemon closed the connection".
    #[cfg(unix)] // The stub writes raw bytes. An elevated process's own pipe fails `dial`.
    #[tokio::test]
    async fn an_oversized_frame_drops_the_session() {
        use tokio::io::AsyncWriteExt;
        let home = tempfile::tempdir().unwrap();
        let socket = home.path().join("stub.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            // A length prefix past MAX_FRAME_BYTES; the peer stays up.
            stream.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            drop(stream);
        });
        let conn = dial(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(DaemonSession::over_stub(
            conn,
            "oversized",
            socket,
            home.path().to_path_buf(),
        ));

        let err = ping(&state).await;
        assert!(err.message.contains("frame too large"), "{}", err.message);
        assert!(state.lock().await.is_none());
    }

    /// proxd's shutdown notice (request_id 0, `unavailable`, then the session
    /// and the connection close) is transport death even though it arrives
    /// as a wire error: the status ping reads disconnected and the session
    /// drops, instead of a transient "connected" over a closed session.
    #[tokio::test]
    async fn the_daemons_shutdown_notice_drops_the_session() {
        let home = tempfile::tempdir().unwrap();
        let (listener, socket) = stub_listener(home.path()).await;
        tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.unwrap();
            let _ = conn.recv::<proto::ClientFrame>().await;
            let _ = conn
                .send(&proto::ServerFrame {
                    request_id: 0,
                    body: Some(proto::server_frame::Body::Error(proto::Error {
                        code: "unavailable".into(),
                        message: "daemon shutting down".into(),
                    })),
                })
                .await;
            // Hold the connection open: the notice alone must decide.
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            drop(conn);
        });
        let conn = dial(&socket).await.unwrap();
        let state = DaemonState::default();
        *state.lock().await = Some(DaemonSession::over_stub(
            conn,
            "shutting-down",
            socket,
            home.path().to_path_buf(),
        ));

        let status = status_of(&state).await.unwrap();
        assert!(!status.connected);
        assert!(state.lock().await.is_none());
    }
}
