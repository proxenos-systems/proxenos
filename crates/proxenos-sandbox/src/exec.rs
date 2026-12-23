// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Inputs and outputs of one-shot
//! [`SandboxRegistry::exec_in`](crate::registry::SandboxRegistry::exec_in)
//! calls plus the [`Signal`] enum used by
//! [`SandboxRegistry::signal`](crate::registry::SandboxRegistry::signal).

use crate::spec::EnvEntry;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Why a caller stopped its in-flight exec
/// ([`SandboxRegistry::exec_in_until`](crate::registry::SandboxRegistry::exec_in_until),
/// `owed/release-readiness/t13/03`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecStopCause {
    /// The client disconnected (EOF or a closed peer; a client that
    /// half-closes its write side looks the same and counts as gone).
    ClientDisconnected,
    /// The client sent a frame, readable or not, while its sync exec was in
    /// flight.
    RequestDuringExec,
    /// The daemon began shutting down.
    DaemonShutdown,
}

impl ExecStopCause {
    /// The `sandbox.exec_failed` reason (append-only set,
    /// `proto/audit_events.proto`); the ONE mapping for this enum.
    pub fn reason_str(self) -> &'static str {
        match self {
            Self::ClientDisconnected => "client_disconnected",
            Self::RequestDuringExec => "request_during_exec",
            Self::DaemonShutdown => "daemon_shutdown",
        }
    }
}

/// A caller's stop for one in-flight exec: fired at most once, with its
/// cause, which the exec's `sandbox.exec_failed` row names.
#[derive(Clone, Debug, Default)]
pub struct ExecStop {
    token: CancellationToken,
    cause: Arc<OnceLock<ExecStopCause>>,
    ended: Arc<AtomicBool>,
}

impl ExecStop {
    /// A stop that has not fired; never firing it is plain `exec_in`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Fire the stop. The first cause wins; later calls are no-ops.
    pub fn stop(&self, cause: ExecStopCause) {
        // Set before the cancel, so every waiter woken by it sees a cause.
        let _ = self.cause.set(cause);
        self.token.cancel();
    }

    /// Whether the stop has fired.
    pub fn is_stopped(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Resolves once the stop fires, with its cause.
    pub async fn stopped(&self) -> ExecStopCause {
        self.token.cancelled().await;
        // Always set: only `stop` cancels the private token, after setting.
        // A debug build fails loudly if that ever breaks; a release build
        // never panics on the exec path.
        let cause = self.cause.get().copied();
        debug_assert!(cause.is_some(), "an ExecStop fired without a cause");
        cause.unwrap_or(ExecStopCause::ClientDisconnected)
    }

    /// Record that the stop ended the operation: an exec it signalled or
    /// never started, or a wait it cut short. Set by whoever acts on the
    /// stop, so the caller can tell a result the stop caused from one that
    /// finished on its own.
    pub fn mark_ended(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }

    /// Whether the stop ended the operation ([`Self::mark_ended`]).
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

/// One command to execute inside an existing native sandbox via
/// `exec_in`. The supervisor enforces the wall-clock independently
/// from the sandbox's own lifetime cap.
#[derive(Debug, Clone)]
pub struct ExecCommand {
    /// Argv: `argv\[0\]` is the program name, `argv\[1..\]` are
    /// the arguments. Resolved against the sandbox's PATH.
    pub argv: Vec<String>,
    /// Additional env applied on top of the sandbox's create-time
    /// env. Credential-sourced entries resolve at exec-spawn time
    /// and zeroize before the child gains control.
    pub env: Vec<EnvEntry>,
    /// Working directory inside the sandbox.
    pub cwd: Option<PathBuf>,
    /// Bytes written to the child's stdin before close.
    pub stdin: Option<Vec<u8>>,
    /// Whether the supervisor captures stdout into the report.
    /// `false` lets stdout flow to the sandbox's tty / log sink.
    pub capture_stdout: bool,
    /// Whether the supervisor captures stderr into the report.
    pub capture_stderr: bool,
    /// Hard wall-clock for this exec invocation; zero disables it.
    /// After this elapses, the daemon sends the exec [`Signal::Term`]
    /// then [`Signal::Kill`] (with a brief grace each) and reports
    /// [`TerminationReason::WallClockExceeded`](crate::TerminationReason::WallClockExceeded),
    /// whether or not the guest confirms the exit. A request the control
    /// channel never took before then gets the same report with no signal
    /// sent; the audit row's detail says which case happened.
    pub wall_time: Duration,
}

/// What an `exec_in` returned.
#[derive(Debug, Clone)]
pub struct ExecutionReport {
    /// Process exit code. `None` if the process did not exit on
    /// its own (`termination` is then `Some(...)`).
    pub exit_code: Option<i32>,
    /// Why the supervisor ended the exec, if it did. `None` when
    /// the child exited under its own control with `exit_code`
    /// populated.
    pub termination: Option<crate::sandbox::TerminationReason>,
    /// Captured stdout if `ExecCommand::capture_stdout` was set: its end, when
    /// the output was over proxd's limit.
    pub stdout: Option<Vec<u8>>,
    /// Bytes of stdout that proxd left out before `stdout`; `Some(0)` when it is
    /// whole, `None` when it was not captured or the sender cannot say.
    pub stdout_left_out: Option<u64>,
    /// Captured stderr if `ExecCommand::capture_stderr` was set, as `stdout`.
    pub stderr: Option<Vec<u8>>,
    /// Bytes of stderr that proxd left out before `stderr`, as `stdout_left_out`.
    pub stderr_left_out: Option<u64>,
    /// Wall-clock time the exec actually ran for.
    pub wall_time_elapsed: Duration,
    /// Peak resident set size observed across the exec's lifetime,
    /// in bytes. Reported when the backend can supply it; otherwise
    /// `0`.
    pub peak_memory_bytes: u64,
}

/// Signals the supervisor sends to a native sandbox via
/// [`SandboxRegistry::signal`](crate::registry::SandboxRegistry::signal).
///
/// `#[non_exhaustive]`: backend-specific signals (e.g., realtime
/// signals) may extend the set if a future driver needs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Signal {
    /// SIGTERM (graceful shutdown).
    Term,
    /// SIGKILL (uncatchable termination).
    Kill,
    /// SIGINT (interactive interrupt).
    Int,
    /// SIGHUP (controlling-terminal hangup).
    Hup,
    /// SIGUSR1 (user-defined).
    Usr1,
    /// SIGUSR2 (user-defined).
    Usr2,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `sandbox.exec_failed` reasons are append-only: each cause's string
    /// is pinned here, so a rename cannot ship green.
    #[test]
    fn exec_stop_cause_reason_strs_are_the_pinned_table() {
        let table = [
            (ExecStopCause::ClientDisconnected, "client_disconnected"),
            (ExecStopCause::RequestDuringExec, "request_during_exec"),
            (ExecStopCause::DaemonShutdown, "daemon_shutdown"),
        ];
        for (cause, reason) in table {
            assert_eq!(cause.reason_str(), reason, "{cause:?}");
        }
    }
}
