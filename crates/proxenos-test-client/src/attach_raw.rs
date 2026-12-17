// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `sandbox attach --raw`: a program, not a person, on the other end.
//!
//! An attach starts the guest program on a terminal in the kernel's
//! default cooked mode, and bytes that reach that terminal before the
//! program switches it to raw are echoed, edited or turned into signals
//! (`0x03` becomes SIGINT). A program that speaks the moment the attach
//! opens loses its first bytes that way. `--raw` closes the window from
//! this side: the guest command becomes a short `sh` line that runs
//! `stty raw -echo`, prints a one-time marker, then `exec`s the program,
//! and the client sends no input until that marker has come back. The
//! marker is stripped from the output, wherever the frames split it.
//!
//! This is the client's half only; the guest needs `sh` and `stty`, and a
//! guest without them is refused by name. The relay in `attach_relay.rs`
//! drives [`RawRelay`]; everything here is plain data so the tests run on
//! every platform.
//!
//! The wait for the marker is bounded twice: by [`SCAN_LIMIT`] bytes and by
//! [`MARKER_DEADLINE`]. Until the marker, local input is held unscanned, so
//! the `~.` escape cannot end a stalled wait; the deadline does.
//!
//! The tests pin the decisions made here. Their call sites in `main.rs` and
//! `attach_relay.rs` are not pinned by a unit test, bar what the relay's
//! `--raw` echo pin needs (input admitted once the marker comes, the marker
//! kept out of the output): in `sandbox_attach` and its relay, the
//! [`wrap_argv`] call and the [`RawRelay`] built from the same nonce, the
//! stdin gate on [`RawRelay::admits_stdin`], the [`MARKER_DEADLINE`] arm
//! and its [`RawRelay::on_deadline`] mapping, the mapping of
//! [`RawRelay::on_output`]'s and [`RawRelay::on_exit`]'s errors to a
//! refusal, the use of [`OutputStep::stdout`] in place of the chunk and the
//! report of [`OutputStep::dropped`], the [`eof_bytes`] call, the report of
//! [`RawRelay::held`], the `before_ready` flag a detach's record takes from
//! [`RawRelay::admits_stdin`], the skipped reset epilogue and the skipped
//! alternate-screen observer that feeds it, and the release of the relay's
//! state on each way the loop ends; in `main`, the refusal when stdout is a
//! terminal and the closing record's move to stderr. Only a live attach
//! exercises them.

/// The guest-side line. `$0` carries the run's nonce (see [`wrap_argv`]),
/// so the marker is never part of the command text the guest echoes back
/// before `stty` runs. `stty` is checked first so a guest without it is
/// named, not mistaken for one without `sh`. `exec` takes the program's
/// name as given: bash's `exec` reads a leading `-` in it as an option;
/// what dash's does with one was not measured.
const WRAP: &str = concat!(
    "command -v stty >/dev/null 2>&1 || { printf %s \"$0-NOSTTY\"; exit 127; }; ",
    "stty raw -echo || { printf %s \"$0-STTYFAIL\"; exit 126; }; ",
    "printf %s \"$0-READY\"; exec \"$@\""
);

/// Output kept while waiting for the marker. Nothing runs in the guest
/// before `stty`, so more than this means a broken guest, not a slow one.
pub const SCAN_LIMIT: usize = 64 * 1024;

/// How much of the bytes dropped before the marker a report quotes; the
/// count is always the whole.
pub const REPORT_PREFIX: usize = 256;

/// The stderr line for bytes the guest printed before the marker: their
/// count, and at most [`REPORT_PREFIX`] of them, escaped.
pub fn dropped_report(dropped: &[u8]) -> String {
    let (cut, quoted) = bounded_quote(dropped);
    format!(
        "--raw: dropped {} byte(s) the guest printed before it was ready{cut}: {quoted}",
        dropped.len()
    )
}

/// The one bounded quote both reports use: at most [`REPORT_PREFIX`] bytes,
/// escaped, and the note that says so when that cut any.
fn bounded_quote(bytes: &[u8]) -> (String, String) {
    let shown = &bytes[..bytes.len().min(REPORT_PREFIX)];
    let cut = if shown.len() < bytes.len() {
        format!(" (the first {REPORT_PREFIX})")
    } else {
        String::new()
    };
    (cut, format!("{:?}", String::from_utf8_lossy(shown)))
}

/// How long the client waits for the marker before refusing. The handshake
/// is a few shell builtins and one `stty`, so a guest still silent after
/// this is stalled, not slow.
pub const MARKER_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// The argv an attach runs under `--raw`: the program behind the
/// handshake line. `nonce` is fresh per run.
pub fn wrap_argv(nonce: &str, argv: &[String]) -> Vec<String> {
    let mut wrapped = vec![
        "sh".to_string(),
        "-c".to_string(),
        WRAP.to_string(),
        nonce.to_string(),
    ];
    wrapped.extend(argv.iter().cloned());
    wrapped
}

/// What to send the guest when local stdin ends. A frame carries bytes,
/// not an end-of-input, so piped input in cooked mode ends with the line
/// discipline's ^D. Under `--raw` 0x04 is just data and would reach the
/// program as a byte, so nothing is sent; a person at a terminal ends the
/// session their own way.
pub fn eof_bytes(raw: bool, stdin_is_tty: bool) -> Option<Vec<u8>> {
    (!raw && !stdin_is_tty).then(|| vec![0x04])
}

/// Why a `--raw` attach could not start the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawError {
    /// The guest has no `stty`.
    NoStty,
    /// `stty raw -echo` ran and failed.
    SttyFailed,
    /// The session ended before the marker: most likely the guest has no
    /// `sh`. `output` is what the guest printed (its own error, if any);
    /// the message quotes at most [`REPORT_PREFIX`] bytes of it.
    EndedBeforeReady { output: Vec<u8> },
    /// [`SCAN_LIMIT`] bytes arrived without the marker.
    NoMarker,
    /// [`MARKER_DEADLINE`] passed without the marker.
    NoMarkerInTime,
}

impl std::fmt::Display for RawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const NEEDS: &str = "--raw needs sh and stty in the guest";
        match self {
            Self::NoStty => write!(f, "the guest has no stty; {NEEDS}"),
            Self::SttyFailed => write!(f, "`stty raw -echo` failed in the guest; {NEEDS}"),
            Self::EndedBeforeReady { output } => {
                let (cut, quoted) = bounded_quote(output);
                write!(
                    f,
                    "the session ended before the ready marker, most likely because the guest \
                     could not start sh; {NEEDS}. The guest printed {} byte(s){cut}: {quoted}",
                    output.len()
                )
            }
            Self::NoMarker => write!(
                f,
                "the guest printed {SCAN_LIMIT} bytes without the ready marker; {NEEDS}"
            ),
            Self::NoMarkerInTime => write!(
                f,
                "the guest did not print the ready marker within {} s; {NEEDS}",
                MARKER_DEADLINE.as_secs()
            ),
        }
    }
}

/// What one output chunk does while `--raw` is in force.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OutputStep {
    /// Bytes for the client's stdout: the guest program's own output.
    pub stdout: Vec<u8>,
    /// Bytes the guest printed before the marker, dropped from stdout and
    /// reported once on stderr. Normally empty.
    pub dropped: Vec<u8>,
    /// The handshake failed; the attach ends with this error.
    pub error: Option<RawError>,
}

/// The `--raw` side of the relay: scans output for the run's markers and
/// holds input until the guest is ready.
#[derive(Debug)]
pub struct RawRelay {
    ready_marker: Vec<u8>,
    no_stty_marker: Vec<u8>,
    stty_failed_marker: Vec<u8>,
    waiting: Option<Vec<u8>>,
}

impl RawRelay {
    pub fn new(nonce: &str) -> Self {
        Self {
            ready_marker: format!("{nonce}-READY").into_bytes(),
            no_stty_marker: format!("{nonce}-NOSTTY").into_bytes(),
            stty_failed_marker: format!("{nonce}-STTYFAIL").into_bytes(),
            waiting: Some(Vec::new()),
        }
    }

    /// May local input go to the guest yet? Not before the marker: until
    /// then the guest terminal may still be cooked.
    pub fn admits_stdin(&self) -> bool {
        self.waiting.is_none()
    }

    /// One output chunk from the guest. An `error` in the step ends the
    /// relay: the caller stops there, and a later call is undefined (the
    /// marker scan resumes past bytes it has already judged).
    pub fn on_output(&mut self, chunk: &[u8]) -> OutputStep {
        let Some(buf) = self.waiting.as_mut() else {
            return OutputStep {
                stdout: chunk.to_vec(),
                ..OutputStep::default()
            };
        };
        let before = buf.len();
        buf.extend_from_slice(chunk);
        if let Some(at) = find_new(buf, before, &self.ready_marker) {
            let stdout = buf[at + self.ready_marker.len()..].to_vec();
            let mut dropped = std::mem::take(buf);
            dropped.truncate(at);
            self.waiting = None;
            return OutputStep {
                stdout,
                dropped,
                error: None,
            };
        }
        // A refusal marker is the wrapper's, not the guest's: the held
        // bytes stop before it, so the report quotes only what the guest
        // printed.
        let error = if let Some(at) = find_new(buf, before, &self.no_stty_marker) {
            buf.truncate(at);
            Some(RawError::NoStty)
        } else if let Some(at) = find_new(buf, before, &self.stty_failed_marker) {
            buf.truncate(at);
            Some(RawError::SttyFailed)
        } else if buf.len() > SCAN_LIMIT {
            Some(RawError::NoMarker)
        } else {
            None
        };
        OutputStep {
            error,
            ..OutputStep::default()
        }
    }

    /// The program's session ended. Before the marker, that is a refusal:
    /// the program never ran. (A `stty` marker is named by
    /// [`on_output`](Self::on_output) as it arrives, which ends the relay.)
    pub fn on_exit(&mut self) -> Option<RawError> {
        let output = self.waiting.take()?;
        Some(RawError::EndedBeforeReady { output })
    }

    /// [`MARKER_DEADLINE`] passed. Before the marker, that is a refusal.
    pub fn on_deadline(&self) -> Option<RawError> {
        self.waiting.as_ref().map(|_| RawError::NoMarkerInTime)
    }

    /// What the guest printed while the marker was awaited, for the report
    /// when the attach ends some other way first. Empty once ready.
    pub fn held(&self) -> &[u8] {
        self.waiting.as_deref().unwrap_or_default()
    }
}

/// Where `needle` first occurs in `buf`, searching only the part the bytes
/// from `before` on can complete: an earlier match would have ended the
/// wait already, so each chunk costs its own length, not the whole held
/// buffer's. That cost is not pinned: a full rescan gives the same answers,
/// and a timing test would be flaky.
fn find_new(buf: &[u8], before: usize, needle: &[u8]) -> Option<usize> {
    let from = before.saturating_sub(needle.len().saturating_sub(1));
    buf[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| from + at)
}
