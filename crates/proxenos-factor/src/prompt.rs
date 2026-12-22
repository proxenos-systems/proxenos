// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Readiness step 8 and the PIN entry (gortyn/phase-7, P7-11): the prompt
//! program, found among fixed absolute paths in the stated order — the
//! OpenSSH askpass convention first (they show the whole sheet line, G10),
//! then GnuPG pinentry — never `PATH`, an environment variable or a config
//! key. The prompt text IS the sheet line (`<sheet> — YubiKey PIN:`).
//!
//! **askpass** takes the text as its one argument and prints the PIN on
//! stdout; a non-zero exit is a cancel, an empty line or a death by a
//! signal no answer.
//!
//! **pinentry** is driven over its Assuan protocol, never by exit status
//! (7.0 G10: pinentry-qt refused a 2,048-byte line before any window and
//! exited 0 with no PIN). A PIN is ONLY a `D` line followed by `OK`; an
//! `ERR` carrying GPG's "cancelled" code is a cancel; anything else — the
//! description refused, `OK` with no `D` line, EOF, an exit 0 with no PIN —
//! is NO ANSWER, and no VERIFY is ever sent for it (operator ruling
//! 2026-10-14). The description is the WHOLE sheet line when its `SETDESC`
//! line fits Assuan's limit ([`ASSUAN_MAX_LINE`]); proxd's sheet is at most
//! 511 characters (`approval/sheet.rs::MAX_SHEET_CHARS`), so it always does.
//! A line that would not fit is never truncated: no prompt is shown, no
//! answer (spent after `ready`, as every post-`ready` failure; ruled Q-B).
//!
//! The PIN lives in a `Zeroizing` buffer from the pipe on; it is never
//! logged and never leaves the process except in the one VERIFY.

use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use zeroize::Zeroizing;

use crate::session::Display;
use crate::sign::PinEntry;

/// The prompt programs, in discovery order: the OpenSSH askpass convention
/// (Fedora's and Debian's own `ssh-askpass` names, KDE's ksshaskpass, the
/// GNOME prompter's askpass), then GnuPG's pinentry. odin (Aurora, KDE)
/// resolves the first (7.0 preflight: `ssh-askpass` → `gnome-ssh-askpass`).
pub(crate) const PROMPT_PATHS: [&str; 7] = [
    "/usr/libexec/openssh/ssh-askpass",
    "/usr/lib/ssh/ssh-askpass",
    "/usr/bin/ssh-askpass",
    "/usr/bin/ksshaskpass",
    "/usr/libexec/seahorse/ssh-askpass",
    "/usr/bin/pinentry-gnome3",
    "/usr/bin/pinentry-qt",
];

/// The longest Assuan line, in bytes, newline excluded: libassuan's
/// `ASSUAN_LINELENGTH` is 1002 with the newline. Measured 2026-10-14 on
/// pinentry 1.3.3: `SETDESC` + 993 bytes (1001) → `OK`; + 994 → "Line passed
/// to IPC too long".
pub(crate) const ASSUAN_MAX_LINE: usize = 1001;

/// The suffix the prompt text carries after the sheet line.
const PIN_SUFFIX: &str = " — YubiKey PIN:";

/// The most bytes read for a PIN (a PIV PIN is at most 8; the slack lets an
/// over-long entry be seen, and refused, rather than cut).
const MAX_PIN_BYTES: usize = 256;
/// The most bytes of other pinentry output read before giving up.
const MAX_ASSUAN_BYTES: usize = 16 * 1024;
/// How long a pinentry has to exit after `BYE` before it is killed, polled
/// every [`FINISH_POLL`] (at most 20 wakeups). Measured on odin 2026-10-14:
/// a WHOLE pinentry run — start, greeting, `BYE`, exit — took 2–3 ms
/// (`pinentry-curses`) and 10–42 ms (`pinentry-qt`, 42 ms cold), so 100 ms
/// is over twice the slowest; the PIN is already in hand, and this bounds
/// only the reap (#647's delta review, D10). The `BYE` reply is not read: a
/// wedged pinentry would block that read with no bound.
const FINISH_GRACE: std::time::Duration = std::time::Duration::from_millis(100);
const FINISH_POLL: std::time::Duration = std::time::Duration::from_millis(5);

/// A resolved prompt program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prompt {
    pub(crate) path: PathBuf,
    pinentry: bool,
}

/// Step 8: the first of `paths` that is an executable regular file.
pub(crate) fn resolve<P: AsRef<Path>>(paths: &[P]) -> Option<Prompt> {
    paths.iter().map(AsRef::as_ref).find_map(|path| {
        // `metadata` follows the link (`ssh-askpass` is one on Fedora).
        let meta = std::fs::metadata(path).ok()?;
        (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then(|| Prompt {
            path: path.to_owned(),
            pinentry: path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("pinentry")),
        })
    })
}

impl Prompt {
    /// Ask for the PIN with `sheet` as the text, on `display`.
    pub(crate) fn ask(&self, display: &Display, sheet: &str) -> PinEntry {
        if self.pinentry {
            self.pinentry(display, sheet, FINISH_GRACE)
        } else {
            self.askpass(display, sheet)
        }
    }

    fn command(&self, display: &Display) -> Command {
        let mut command = Command::new(&self.path);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C.UTF-8")
            .envs(display.vars.iter().map(|(k, v)| (k, v)))
            .stderr(Stdio::null());
        if let Some(home) = std::env::var_os("HOME") {
            command.env("HOME", home);
        }
        command
    }

    fn askpass(&self, display: &Display, sheet: &str) -> PinEntry {
        let spawned = self
            .command(display)
            .arg(format!("{sheet}{PIN_SUFFIX}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn();
        let Ok(mut child) = spawned else {
            return PinEntry::NoAnswer;
        };
        let pin = child.stdout.take().and_then(read_pin);
        match child.wait() {
            Ok(status) if status.success() => match pin {
                Some(pin) if !pin.is_empty() => PinEntry::Entered(pin),
                _ => PinEntry::NoAnswer,
            },
            // A non-zero exit is the program's own cancel; death by a signal
            // is no answer.
            Ok(status) if status.code().is_some() => PinEntry::Cancelled,
            Ok(_) | Err(_) => PinEntry::NoAnswer,
        }
    }

    /// `finish_grace` is [`FINISH_GRACE`], but for the tests, which pass their
    /// own: a loaded machine can take longer to run a fake pinentry's exit.
    fn pinentry(
        &self,
        display: &Display,
        sheet: &str,
        finish_grace: std::time::Duration,
    ) -> PinEntry {
        let description = format!("SETDESC {}", escape(sheet));
        if description.len() > ASSUAN_MAX_LINE {
            return PinEntry::NoAnswer;
        }
        let spawned = self
            .command(display)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn();
        let Ok(child) = spawned else {
            return PinEntry::NoAnswer;
        };
        let mut session = Assuan::new(child);
        let entry = session.converse(&description);
        session.finish(finish_grace);
        entry
    }
}

/// One stdout line, the PIN, without its newline; `None` past the bound.
///
/// No copy of the PIN is left behind: the buffer is allocated once with the
/// take's limit as its capacity (`MAX_PIN_BYTES + 1`), so `read_to_end`
/// never reallocates it (no freed, unzeroized copy), and its stack probe —
/// std's `read_to_end` probes on the stack only when the spare capacity is
/// under 32 bytes at the start, or once the vector is full — finds the take
/// exhausted and copies nothing. That rests on std's `read_to_end` internals,
/// not a documented guarantee; `Assuan::read_line` reads byte-wise instead
/// (the gortyn/phase-7 code security review's S23, F2-4).
fn read_pin(out: impl std::io::Read) -> Option<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(Vec::with_capacity(MAX_PIN_BYTES + 1));
    out.take(MAX_PIN_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > MAX_PIN_BYTES {
        return None;
    }
    let end = buf.iter().position(|b| *b == b'\n').unwrap_or(buf.len());
    buf.truncate(end);
    Some(buf)
}

/// Assuan's escaping for a command argument: `%`, CR and LF.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            c => out.push(c),
        }
    }
    out
}

/// GPG's error code for "operation cancelled" (`GPG_ERR_CANCELED`), in the
/// low 16 bits of an Assuan `ERR` code (the high bits name the source).
const GPG_ERR_CANCELED: u32 = 99;

struct Assuan {
    child: Child,
    /// Unbuffered: see [`Assuan::read_line`].
    output: std::process::ChildStdout,
    read: usize,
}

enum Reply {
    Ok,
    Err(u32),
    /// EOF, an over-long exchange, an INQUIRE, or anything unreadable.
    Broken,
}

impl Assuan {
    fn new(mut child: Child) -> Self {
        let stdout = child.stdout.take().expect("piped");
        Self {
            child,
            output: stdout,
            read: 0,
        }
    }

    fn converse(&mut self, description: &str) -> PinEntry {
        // The greeting, then each setting, each answered OK.
        let settings = [
            description,
            "SETPROMPT YubiKey PIN:",
            "SETTITLE Proxenos approval",
        ];
        if !matches!(self.reply(None), Reply::Ok) {
            return PinEntry::NoAnswer;
        }
        for line in settings {
            if !self.send(line) || !matches!(self.reply(None), Reply::Ok) {
                return PinEntry::NoAnswer;
            }
        }
        if !self.send("GETPIN") {
            return PinEntry::NoAnswer;
        }
        let mut pin = None;
        match self.reply(Some(&mut pin)) {
            Reply::Ok => match pin {
                Some(pin) if !pin.is_empty() => PinEntry::Entered(pin),
                _ => PinEntry::NoAnswer,
            },
            Reply::Err(code) if code & 0xffff == GPG_ERR_CANCELED => PinEntry::Cancelled,
            Reply::Err(_) | Reply::Broken => PinEntry::NoAnswer,
        }
    }

    fn send(&mut self, line: &str) -> bool {
        let Some(stdin) = self.child.stdin.as_mut() else {
            return false;
        };
        writeln!(stdin, "{line}")
            .and_then(|()| stdin.flush())
            .is_ok()
    }

    /// Read to the next `OK` / `ERR`, skipping status and comment lines; a
    /// `D` line is the PIN when `pin` asks for one, and a protocol break
    /// otherwise.
    fn reply(&mut self, mut pin: Option<&mut Option<Zeroizing<Vec<u8>>>>) -> Reply {
        loop {
            let Some(line) = self.read_line() else {
                return Reply::Broken;
            };
            if line.as_slice() == b"OK" || line.starts_with(b"OK ") {
                return Reply::Ok;
            }
            if let Some(rest) = line.strip_prefix(b"ERR ") {
                let code = rest
                    .split(|b| *b == b' ')
                    .next()
                    .and_then(|c| std::str::from_utf8(c).ok())
                    .and_then(|c| c.parse().ok());
                return code.map_or(Reply::Broken, Reply::Err);
            }
            if line.starts_with(b"S ") || line.starts_with(b"#") {
                continue;
            }
            match (line.strip_prefix(b"D "), pin.as_deref_mut()) {
                (Some(data), Some(slot)) if slot.is_none() => match unescape(data) {
                    Some(value) if value.len() <= MAX_PIN_BYTES => *slot = Some(value),
                    _ => return Reply::Broken,
                },
                _ => return Reply::Broken,
            }
        }
    }

    /// One line, its `\n` dropped, or `None` at EOF, an error, a line past
    /// [`ASSUAN_MAX_LINE`], or an exchange past [`MAX_ASSUAN_BYTES`]. Read a
    /// byte at a time straight into a zeroizing buffer sized for the longest
    /// line: no copy of a `D` line (the PIN) is left in a reader's buffer or
    /// in a vector freed by a reallocation (sub-PR 2's local review).
    fn read_line(&mut self) -> Option<Zeroizing<Vec<u8>>> {
        let mut line = Zeroizing::new(Vec::with_capacity(ASSUAN_MAX_LINE));
        let mut byte = [0u8; 1];
        loop {
            match self.output.read(&mut byte) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
            self.read += 1;
            if self.read > MAX_ASSUAN_BYTES {
                return None;
            }
            if byte[0] == b'\n' {
                return Some(line);
            }
            if line.len() == ASSUAN_MAX_LINE {
                return None;
            }
            line.push(byte[0]);
        }
    }

    /// Say goodbye and reap: a pinentry exiting cleanly is waited for, up to
    /// `grace`, polled — no fixed delay, no kill of a clean exit
    /// (#647's review, F9; D10); one that lingers past it is killed.
    fn finish(mut self, grace: std::time::Duration) {
        let _ = self.send("BYE");
        drop(self.child.stdin.take());
        let deadline = std::time::Instant::now() + grace;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(FINISH_POLL);
                }
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Assuan's `%XX` decoding of a `D` line.
fn unescape(data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(data.len()));
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'%' {
            let hex = std::str::from_utf8(data.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "prompt_tests.rs"]
mod tests;
