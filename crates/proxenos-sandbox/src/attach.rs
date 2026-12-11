// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Inputs and the live duplex handle of an interactive PTY exec
//! ([`SandboxRegistry::attach_in`](crate::registry::SandboxRegistry::attach_in),
//! v1.0/8.1).
//!
//! Where [`ExecCommand`](crate::exec::ExecCommand) is one-shot —
//! send, collect, await the report — an attach stays live: the
//! caller pumps terminal input/resizes in through [`AttachSession`]
//! and consumes output/exit as [`AttachEvent`]s until the child
//! ends. The session's methods build the `PtyInput` / `PtyResize` /
//! `PtyClose` control frames with the exec_id pinned at
//! construction, so a consumer (the kernel's attach relay) never
//! touches frame internals and structurally cannot address another
//! exec — part of the "attach adds no new authority" posture.

use crate::error::SandboxError;
use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
use proxenos_proto::sandbox_control::{PtyClose, PtyInput, PtyResize, SandboxControlFrame};
use std::path::PathBuf;
use tokio::sync::mpsc;

/// One interactive command to run on a fresh PTY inside an existing
/// native sandbox. The terminal-shaped sibling of
/// [`ExecCommand`](crate::exec::ExecCommand): no stdin payload, no
/// capture flags, no per-exec wall clock (an interactive session has
/// no natural timeout; the sandbox-lifetime wall clock still
/// applies), and env is **literal-only** — the attach path
/// structurally carries no credential entries (create-time
/// `CredentialEnv` delivery already covers the sandbox's children).
#[derive(Debug, Clone)]
pub struct AttachCommand {
    /// Argv: `argv[0]` is the program, resolved against the
    /// sandbox's PATH.
    pub argv: Vec<String>,
    /// Literal `(name, value)` env applied on top of the sandbox's
    /// create-time env.
    pub env: Vec<(String, String)>,
    /// Working directory inside the sandbox.
    pub cwd: Option<PathBuf>,
    /// Initial terminal rows; `0` leaves the kernel default for the
    /// client's first resize to fill in.
    pub rows: u32,
    /// Initial terminal columns; `0` as above.
    pub cols: u32,
    /// `TERM` for the child. Empty selects the default
    /// ([`DEFAULT_TERM`]); the resolved value always wins over a
    /// `TERM` in `env` (the daemon guarantees the variable is set —
    /// design-notes decision 3).
    pub term: String,
}

/// `TERM` injected when [`AttachCommand::term`] is empty.
pub const DEFAULT_TERM: &str = "xterm-256color";

/// One downstream event of a live attach.
#[derive(Debug)]
pub enum AttachEvent {
    /// A chunk of PTY master bytes (the child's merged terminal
    /// output, in order).
    Output(Vec<u8>),
    /// The child ended; always the final event. Same semantics as
    /// `ExitFrame`: `signal != 0` means killed-by-signal (with
    /// `exit_code = -1`), otherwise a normal exit.
    Exit {
        /// Process exit code; `-1` when killed by signal.
        exit_code: i32,
        /// Terminating signal; `0` on a normal exit.
        signal: i32,
    },
}

/// Live duplex handle to one PTY exec, returned by `attach_in`.
///
/// Dropping the session does NOT hang the terminal up — call
/// [`AttachSession::close`] when the client detaches. (The exit
/// bookkeeping — audit + control-channel slot — lives with the
/// backend and outlives this handle either way.)
#[derive(Debug)]
pub struct AttachSession {
    input: AttachInput,
    events: mpsc::Receiver<AttachEvent>,
}

impl AttachSession {
    /// Assemble a session from its parts. Crate-internal: only the
    /// control-channel attach start builds one.
    pub(crate) fn new(
        exec_id: i64,
        outgoing: mpsc::Sender<SandboxControlFrame>,
        events: mpsc::Receiver<AttachEvent>,
    ) -> Self {
        Self {
            input: AttachInput { exec_id, outgoing },
            events,
        }
    }

    /// The session's input side as its own handle, so one task can send
    /// input while another waits on [`Self::next_event`] (t13/151: a relay
    /// that did both in one loop stalled on a program that writes its
    /// output before it reads a large input).
    pub fn input(&self) -> AttachInput {
        self.input.clone()
    }

    /// Next downstream event. `None` means the control channel died
    /// without an exit (sandbox teardown / entrypoint disconnect) —
    /// the caller should treat the session as over.
    pub async fn next_event(&mut self) -> Option<AttachEvent> {
        self.events.recv().await
    }

    /// Write terminal input to the child: [`AttachInput::send_stdin`].
    pub async fn send_stdin(&self, chunk: Vec<u8>) -> Result<(), SandboxError> {
        self.input.send_stdin(chunk).await
    }

    /// Propagate a client terminal resize: [`AttachInput::resize`].
    pub async fn resize(&self, rows: u32, cols: u32) -> Result<(), SandboxError> {
        self.input.resize(rows, cols).await
    }

    /// Hang the terminal up: [`AttachInput::close`].
    pub async fn close(&self) {
        self.input.close().await;
    }
}

/// The input side of one [`AttachSession`]: the frames toward the guest
/// for its exec id, on the sandbox's outgoing FIFO. Cloning is cheap and
/// shares the same FIFO.
#[derive(Debug, Clone)]
pub struct AttachInput {
    exec_id: i64,
    outgoing: mpsc::Sender<SandboxControlFrame>,
}

impl AttachInput {
    /// Write terminal input to the child. Control characters are
    /// just bytes (`0x03` raises SIGINT via the guest line
    /// discipline — no signal plumbing on this path).
    pub async fn send_stdin(&self, chunk: Vec<u8>) -> Result<(), SandboxError> {
        self.send(ScfBody::PtyInput(PtyInput {
            exec_id: self.exec_id,
            chunk,
        }))
        .await
    }

    /// Propagate a client terminal resize (`TIOCSWINSZ` in-guest).
    pub async fn resize(&self, rows: u32, cols: u32) -> Result<(), SandboxError> {
        self.send(ScfBody::PtyResize(PtyResize {
            exec_id: self.exec_id,
            rows,
            cols,
        }))
        .await
    }

    /// Hang the terminal up (the client detached): the guest closes
    /// the PTY master and the child's session receives SIGHUP. Best
    /// effort — a dead control channel means the sandbox is already
    /// gone.
    pub async fn close(&self) {
        let _ = self
            .send(ScfBody::PtyClose(PtyClose {
                exec_id: self.exec_id,
            }))
            .await;
    }

    async fn send(&self, body: ScfBody) -> Result<(), SandboxError> {
        self.outgoing
            .send(SandboxControlFrame { body: Some(body) })
            .await
            .map_err(|_| SandboxError::Backend("control channel closed".into()))
    }
}
