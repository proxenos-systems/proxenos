// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The operator's own terminal around a `sandbox attach`: the `~.` escape
//! on the way in, and leaving the terminal usable on the way out.
//!
//! None of this is the security filter (`attach_filter.rs`): that decides
//! what may reach the terminal; this puts the terminal back the way the
//! operator's shell expects it, whatever the sandbox's program left set.

/// The client-side escape, as ssh has it: `~` right after a newline the
/// operator typed (or at the very start) begins an escape; `~.` detaches,
/// `~~` sends one `~`, and `~` before anything else sends both bytes.
#[derive(Debug)]
pub struct EscapeScanner {
    at_line_start: bool,
    pending_tilde: bool,
}

impl Default for EscapeScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl EscapeScanner {
    pub fn new() -> Self {
        Self {
            at_line_start: true,
            pending_tilde: false,
        }
    }

    /// Scan typed bytes, appending what goes to the sandbox to `out`.
    /// Returns true on `~.`; the bytes after it are not sent.
    pub fn scan(&mut self, input: &[u8], out: &mut Vec<u8>) -> bool {
        for &b in input {
            if self.pending_tilde {
                self.pending_tilde = false;
                match b {
                    b'.' => return true,
                    b'~' => {
                        out.push(b'~');
                        self.at_line_start = false;
                        continue;
                    }
                    _ => out.push(b'~'),
                }
            } else if self.at_line_start && b == b'~' {
                self.pending_tilde = true;
                continue;
            }
            out.push(b);
            // Raw mode: Enter arrives as CR.
            self.at_line_start = b == b'\r' || b == b'\n';
        }
        false
    }
}

/// Watches what was written for the alternate screen (`CSI ? 1049 h`, and
/// the older 47 and 1047) so the epilogue leaves it only if the program
/// left it on: an unconditional `?1049l` would restore a cursor nobody
/// saved.
#[derive(Debug, Default)]
pub struct AltScreenObserver {
    state: Obs,
    params: Vec<u32>,
    on: Option<u32>,
}

#[derive(Debug, Default)]
enum Obs {
    #[default]
    Ground,
    Esc,
    Csi,
    Private,
}

/// Parameters kept per sequence; a longer list is not a mode switch anyone
/// writes.
const MAX_PARAMS: usize = 16;

impl AltScreenObserver {
    pub fn observe(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = match (std::mem::take(&mut self.state), b) {
                (_, 0x1b) => Obs::Esc,
                (Obs::Esc, b'[') => Obs::Csi,
                (Obs::Csi, b'?') => {
                    self.params.clear();
                    self.params.push(0);
                    Obs::Private
                }
                (Obs::Private, b'0'..=b'9') => {
                    if let Some(p) = self.params.last_mut() {
                        *p = p.saturating_mul(10).saturating_add(u32::from(b - b'0'));
                    }
                    Obs::Private
                }
                (Obs::Private, b';') => {
                    if self.params.len() < MAX_PARAMS {
                        self.params.push(0);
                    }
                    Obs::Private
                }
                (Obs::Private, final_ @ (b'h' | b'l')) => {
                    for &p in &self.params {
                        if matches!(p, 47 | 1047 | 1049) {
                            self.on = (final_ == b'h').then_some(p);
                        }
                    }
                    Obs::Ground
                }
                // C0 controls execute inside a CSI without ending it.
                (Obs::Private, 0x00..=0x1f) => Obs::Private,
                _ => Obs::Ground,
            };
        }
    }

    /// The mode that put the alternate screen on, if it is still on.
    pub fn alt_screen(&self) -> Option<u32> {
        self.on
    }
}

/// What the client writes when a session ends, before it restores the
/// terminal's line discipline: end whatever the program left half-written,
/// then reset the modes a full-screen program sets and a crashed or
/// killed one leaves on. Every reset is idempotent on a terminal already in
/// that state.
pub fn reset_epilogue(alt_screen: Option<u32>) -> Vec<u8> {
    // CAN aborts an escape sequence in progress; ST ends any string (tmux
    // keeps a DCS open across CAN).
    let mut out = b"\x18\x1b\\".to_vec();
    if let Some(mode) = alt_screen {
        out.extend_from_slice(format!("\x1b[?{mode}l").as_bytes());
    }
    out.extend_from_slice(
        concat!(
            "\x1b]8;;\x1b\\", // close a hyperlink (OSC 8)
            "\x1b[0m",        // SGR reset
            "\x0f\x1b(B",     // G0 selected, and ASCII: no line-drawing glyphs
            "\x1b[?25h",      // cursor visible
            "\x1b[?7h",       // autowrap on
            "\x1b[?1000l",    // mouse reporting off: X11 click,
            "\x1b[?1002l",    //   button-event,
            "\x1b[?1003l",    //   any-event,
            "\x1b[?1006l",    //   SGR encoding,
            "\x1b[?1015l",    //   urxvt encoding
            "\x1b[?1004l",    // focus events off
            "\x1b[?2004l",    // bracketed paste off (zsh turns it back on)
            "\x1b[<99u",      // kitty keyboard: pop the stack; emptied, flags reset
            "\x1b[>4;0m",     // xterm modifyOtherKeys off
            "\x1b[?1l",       // cursor keys normal (DECCKM)
            "\x1b>",          // keypad numeric (DECKPNM)
        )
        .as_bytes(),
    );
    out
}

/// The client's exit status for a session the program ended: its own
/// status, or 128 + N for signal N, as a shell reports it.
pub fn exit_status(exit_code: i32, signal: i32) -> u8 {
    if signal != 0 {
        u8::try_from(128 + signal.clamp(0, 127)).unwrap_or(255)
    } else {
        u8::try_from(exit_code).unwrap_or(255)
    }
}

/// The status for a session that ended without the program's: the client
/// detached, a signal ended it, or the connection failed. ssh's choice.
pub const DETACHED_STATUS: u8 = 255;

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_all(chunks: &[&[u8]]) -> (Vec<u8>, bool) {
        let mut s = EscapeScanner::new();
        let mut out = Vec::new();
        for c in chunks {
            if s.scan(c, &mut out) {
                return (out, true);
            }
        }
        (out, false)
    }

    #[test]
    fn tilde_dot_detaches_at_the_start_and_after_a_newline_only() {
        assert_eq!(scan_all(&[b"~."]), (vec![], true));
        assert_eq!(scan_all(&[b"ls\r~.rest"]), (b"ls\r".to_vec(), true));
        assert_eq!(scan_all(&[b"ls\n~."]), (b"ls\n".to_vec(), true));
        assert_eq!(scan_all(&[b"a~.b"]), (b"a~.b".to_vec(), false));
    }

    #[test]
    fn tilde_tilde_sends_one_and_ends_the_escape() {
        assert_eq!(scan_all(&[b"~~."]), (b"~.".to_vec(), false));
        assert_eq!(scan_all(&[b"~x"]), (b"~x".to_vec(), false));
        // `~` then Enter: both go, and the Enter starts a new line.
        assert_eq!(scan_all(&[b"~\r~."]), (b"~\r".to_vec(), true));
    }

    #[test]
    fn the_escape_survives_a_chunk_boundary() {
        assert_eq!(scan_all(&[b"x\r", b"~", b"."]), (b"x\r".to_vec(), true));
        assert_eq!(scan_all(&[b"\r~", b"~"]), (b"\r~".to_vec(), false));
    }

    #[test]
    fn the_observer_tracks_the_alternate_screen_across_chunks() {
        let mut o = AltScreenObserver::default();
        o.observe(b"\x1b[?10");
        o.observe(b"49h");
        assert_eq!(o.alt_screen(), Some(1049));
        o.observe(b"text \x1b[?1049l");
        assert_eq!(o.alt_screen(), None);
        o.observe(b"\x1b[?25;47h");
        assert_eq!(o.alt_screen(), Some(47));
        // Not private mode, not a mode switch: ignored.
        o.observe(b"\x1b[1049l\x1b[?1049x");
        assert_eq!(o.alt_screen(), Some(47));
    }

    #[test]
    fn the_epilogue_leaves_the_alternate_screen_only_when_it_is_on() {
        let off = reset_epilogue(None);
        assert!(off.starts_with(b"\x18\x1b\\"), "CAN and ST come first");
        assert!(!off.windows(6).any(|w| w == b"\x1b[?104"));
        let on = reset_epilogue(Some(1049));
        assert!(on.windows(8).any(|w| w == b"\x1b[?1049l"));
        for want in [
            &b"\x1b[0m"[..],
            b"\x1b[?25h",
            b"\x1b[?2004l",
            b"\x1b[?1000l",
            b"\x1b>",
        ] {
            assert!(off.windows(want.len()).any(|w| w == want), "{want:?}");
        }
    }

    #[test]
    fn exit_status_follows_the_shell_convention() {
        assert_eq!(exit_status(0, 0), 0);
        assert_eq!(exit_status(3, 0), 3);
        assert_eq!(exit_status(-1, 9), 137);
        assert_eq!(exit_status(-1, 1), 129);
        assert_eq!(exit_status(300, 0), 255);
    }
}
