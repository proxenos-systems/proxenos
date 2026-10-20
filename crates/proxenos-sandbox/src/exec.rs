// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Inputs and outputs of one-shot
//! [`SandboxRegistry::exec_in`](crate::registry::SandboxRegistry::exec_in)
//! calls plus the [`Signal`] enum used by
//! [`SandboxRegistry::signal`](crate::registry::SandboxRegistry::signal).

use crate::spec::EnvEntry;
use std::path::PathBuf;
use std::time::Duration;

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
    /// channel never took before the wall time is an error instead
    /// ([`SandboxError::Backend`](crate::SandboxError::Backend); IPC
    /// `internal`): the command never started.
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
    /// Captured stdout if `ExecCommand::capture_stdout` was set.
    pub stdout: Option<Vec<u8>>,
    /// Captured stderr if `ExecCommand::capture_stderr` was set.
    pub stderr: Option<Vec<u8>>,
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
