// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The banner (gortyn/phase-7, P7-12; decision 9, "as noisy as possible"): at
//! every ask, after `ready` and BEFORE the PIN prompt, a desktop notification
//! carrying the sheet line and the touch cue. `notify-send` (libnotify) at a
//! fixed path, never `PATH`, on the session bus step 7 resolved
//! ([`Display`]'s `DBUS_SESSION_BUS_ADDRESS`), with only the display's names
//! in its environment, as the prompt runs (7.0 G10: `notify-send` from the
//! user manager posted a 2,048-byte line).
//!
//! **Never a refusal.** A display with no bus address skips it; a program that
//! is absent, fails, or outlasts [`POST_WAIT`] (then killed) is let go. Neither
//! is reported: the helper has no channel for a warning — proxd discards its
//! stderr (`runner.rs`, P6-1) and `proxenos-approval/1` has no warning line
//! (decision 14) — the same as the Mac helper's banner.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::session::Display;

/// libnotify's `notify-send`, where Fedora and Debian install it.
pub(crate) const NOTIFY_SEND: &str = "/usr/bin/notify-send";

/// The banner's second line, under the sheet (the Mac helper's `touchCue`):
/// the prompt asks for the PIN, and nothing else says the key must then be
/// touched.
pub(crate) const TOUCH_CUE: &str = "Enter the PIN, then touch the YubiKey when it blinks.";

/// How long the post may take before it is let go: the Mac helper's bound
/// for its `osascript` (7.0 G9 measured 102 ms there). `notify-send` returns
/// once the notification server has it, and a server that never answers
/// would otherwise hold the PIN prompt back.
const POST_WAIT: Duration = Duration::from_secs(1);
const POST_POLL: Duration = Duration::from_millis(10);

/// What became of one post (only the tests read it: nothing is reported).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Banner {
    Posted,
    /// The display carries no session bus address: not run.
    NoBus,
    /// Absent, failed, killed by a signal, or killed at [`POST_WAIT`].
    Failed,
}

/// Post the banner for `sheet` on `display` with `program`.
pub(crate) fn post(program: &Path, display: &Display, sheet: &str) -> Banner {
    let has_bus = display
        .vars
        .iter()
        .any(|(name, value)| *name == "DBUS_SESSION_BUS_ADDRESS" && !value.is_empty());
    if !has_bus {
        return Banner::NoBus;
    }
    let spawned = Command::new(program)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C.UTF-8")
        .envs(display.vars.iter().map(|(k, v)| (k, v)))
        // `--` before the summary: no sheet line is ever read as an option.
        .args(["--app-name", "Proxenos", "--", "Proxenos"])
        .arg(body(sheet))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = spawned else {
        return Banner::Failed;
    };
    let deadline = Instant::now() + POST_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Banner::Posted,
            Ok(Some(_)) => return Banner::Failed,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POST_POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Banner::Failed;
            }
        }
    }
}

/// The sheet line, then [`TOUCH_CUE`]. Notification servers read the body as
/// markup (the Desktop Notifications spec's `body-markup`; GNOME's and KDE's
/// do), so `&`, `<` and `>` are escaped: a sheet always shows as the text
/// proxd wrote, never as a link or styling.
fn body(sheet: &str) -> String {
    let mut body = String::with_capacity(sheet.len() + TOUCH_CUE.len() + 1);
    for c in sheet.chars() {
        match c {
            '&' => body.push_str("&amp;"),
            '<' => body.push_str("&lt;"),
            '>' => body.push_str("&gt;"),
            c => body.push(c),
        }
    }
    body.push('\n');
    body.push_str(TOUCH_CUE);
    body
}

#[cfg(test)]
#[path = "banner_tests.rs"]
mod tests;
