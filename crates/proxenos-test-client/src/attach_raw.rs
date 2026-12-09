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
//! guest without them is refused by name. The relay loop in `main.rs`
//! drives [`RawRelay`]; everything here is plain data so the tests run on
//! every platform.

/// The guest-side line. `$0` carries the run's nonce (see [`wrap_argv`]),
/// so the marker is never part of the command text the guest echoes back
/// before `stty` runs. `stty` is checked first so a guest without it is
/// named, not mistaken for one without `sh`.
const WRAP: &str = concat!(
    "command -v stty >/dev/null 2>&1 || { printf %s \"$0-NOSTTY\"; exit 127; }; ",
    "stty raw -echo || { printf %s \"$0-STTYFAIL\"; exit 126; }; ",
    "printf %s \"$0-READY\"; exec \"$@\""
);

/// Output kept while waiting for the marker. Nothing runs in the guest
/// before `stty`, so more than this means a broken guest, not a slow one.
pub const SCAN_LIMIT: usize = 64 * 1024;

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
    /// `sh`. `output` is what the guest printed (its own error, if any).
    EndedBeforeReady { output: Vec<u8> },
    /// [`SCAN_LIMIT`] bytes arrived without the marker.
    NoMarker,
}

impl std::fmt::Display for RawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const NEEDS: &str = "--raw needs sh and stty in the guest";
        match self {
            Self::NoStty => write!(f, "the guest has no stty; {NEEDS}"),
            Self::SttyFailed => write!(f, "`stty raw -echo` failed in the guest; {NEEDS}"),
            Self::EndedBeforeReady { output } => write!(
                f,
                "the guest could not start sh; {NEEDS}. The guest printed: {:?}",
                String::from_utf8_lossy(output)
            ),
            Self::NoMarker => write!(
                f,
                "the guest printed {SCAN_LIMIT} bytes without the ready marker; {NEEDS}"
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

    /// One output chunk from the guest.
    pub fn on_output(&mut self, chunk: &[u8]) -> OutputStep {
        let Some(buf) = self.waiting.as_mut() else {
            return OutputStep {
                stdout: chunk.to_vec(),
                ..OutputStep::default()
            };
        };
        buf.extend_from_slice(chunk);
        if let Some(at) = find(buf, &self.ready_marker) {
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
        let error = if find(buf, &self.no_stty_marker).is_some() {
            Some(RawError::NoStty)
        } else if find(buf, &self.stty_failed_marker).is_some() {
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
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
