// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Readiness step 7 (gortyn/phase-7, P7-13): a live graphical session the PIN
//! prompt can draw on, and the four names the prompt runs with — AS G10 READ
//! IT (decision 6's candidate chain, the readings that chose it in
//! `docs/prds/gortyn/results/transcripts/M7.0-g10-session-odin.txt`; the
//! spike's `linux/g10-check.sh` is the reading's own instrument, and this is
//! its port).
//!
//! **The one-session rule.** Among the uid's seat-bound graphical logind
//! sessions (`Type=x11|wayland`, `Remote=no`, a `Seat`) whose `State` is not
//! `closing` — `online` counts — there must be EXACTLY ONE, and it must be
//! the `active` one; anything else is `pin_required`. An SSH login is
//! seatless and never counts either way. That session's `LockedHint=yes` is
//! `session_locked`.
//!
//! **The names, per ask, never the helper's own environment** (proxd's is
//! frozen at service start — `runner.rs`'s spawn — and before any login
//! carries no display at all, G10):
//! 1. the user manager's environment (`systemctl --user show-environment`:
//!    what the desktop imported at login), if its display socket connects —
//!    for a wayland session, only a bare `wayland-N` that is the ONE live
//!    `wayland-*` socket under the runtime dir, step 2's own rule (gortyn/7
//!    secreview S3); the manager's `XDG_RUNTIME_DIR` is never read, the
//!    prompt gets `/run/user/<uid>`;
//! 2. else, for an x11 session, its own `Display`; for a wayland session,
//!    the ONE `wayland-*` socket under the runtime dir that connects — two
//!    live is `pin_required` (ambiguity refuses, never guesses).
//!
//! At both steps an x11 session never takes a wayland socket (a nested
//! compositor has no logind session).
//!
//! logind is read through the `loginctl` CLI, a subprocess (no `libsystemd`,
//! no crate): bounded output, a timeout, the C locale; any failure is "no
//! session", `pin_required`, nothing spent. A seat without systemd-logind
//! reads the same way — the box contract says a YubiKey seat has it.

use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::protocol::Failure;

/// Where step 7 reads from. The production values are [`Probe::system`]'s;
/// the test rig points every path at fakes.
#[derive(Debug, Clone)]
pub(crate) struct Probe {
    pub(crate) uid: u32,
    pub(crate) loginctl: PathBuf,
    pub(crate) systemctl: PathBuf,
    /// `/run/user/<uid>`.
    pub(crate) runtime_dir: PathBuf,
    /// `/tmp/.X11-unix`.
    pub(crate) x11_socket_dir: PathBuf,
}

impl Probe {
    pub(crate) fn system(uid: u32) -> Self {
        Self {
            uid,
            loginctl: PathBuf::from("/usr/bin/loginctl"),
            systemctl: PathBuf::from("/usr/bin/systemctl"),
            runtime_dir: PathBuf::from(format!("/run/user/{uid}")),
            x11_socket_dir: PathBuf::from("/tmp/.X11-unix"),
        }
    }
}

/// The environment a prompt (and 7.2b's banner) runs with: only these names,
/// each from the step that won, the display socket proved live.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Display {
    /// Which resolution step won (1 or 2) — the reading 7.2a records.
    pub(crate) step: u8,
    pub(crate) vars: Vec<(&'static str, String)>,
}

impl Display {
    /// The value of one of [`Display::vars`]' names.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.vars
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// The longest output read from one `loginctl` / `systemctl` call.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// How long one such call may take before it counts as "no session".
const CALL_TIMEOUT: Duration = Duration::from_secs(2);

/// The names the user manager imports that a prompt needs, in the order they
/// are passed on. `XAUTHORITY` rides along when the manager has it: an X11
/// prompt under some display managers needs it (the arbiter's note; odin's
/// Wayland session does not show it). Not `XDG_RUNTIME_DIR`: the prompt's
/// libwayland resolves `WAYLAND_DISPLAY` under it, so it is always the dir
/// the socket was checked in (S3).
const STEP_ONE_NAMES: [&str; 4] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XAUTHORITY",
];

/// Step 7. `Ok` names the live display; `Err` is the step's failure.
pub(crate) fn check(probe: &Probe) -> Result<Display, Failure> {
    let session = the_one_session(probe).ok_or(Failure::PinRequired)?;
    if session.locked {
        return Err(Failure::SessionLocked);
    }
    step_one(probe, &session)
        .or_else(|| step_two(probe, &session))
        .ok_or(Failure::PinRequired)
}

struct Session {
    wayland: bool,
    locked: bool,
    display: String,
}

/// The one-session rule, or `None`.
fn the_one_session(probe: &Probe) -> Option<Session> {
    let list = run(
        &probe.loginctl,
        &["list-sessions", "--no-legend", "--no-pager"],
        probe,
    )?;
    let uid = probe.uid.to_string();
    let ids: Vec<&str> = list
        .lines()
        .filter_map(|line| {
            let mut columns = line.split_whitespace();
            let (id, owner) = (columns.next()?, columns.next()?);
            (owner == uid && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(id)
        })
        .collect();
    if ids.is_empty() {
        return None;
    }
    // ONE `show-session` for every id, inside one CALL_TIMEOUT (#647's
    // review, F8): loginctl prints one block per id, separated by a blank
    // line (read on odin 2026-10-14), and fails the whole call when any id
    // is gone — fail closed, nothing spent.
    let mut args = vec!["show-session"];
    args.extend(&ids);
    for name in [
        "Id",
        "Type",
        "Remote",
        "State",
        "Seat",
        "LockedHint",
        "Display",
    ] {
        args.extend(["-p", name]);
    }
    let props = run(&probe.loginctl, &args, probe)?;
    // Blocks are keyed by their own `Id=` line, never by position or count:
    // blank lines before, between or after them are ignored (D8). Every id
    // must be answered exactly once.
    let blocks: Vec<&str> = props
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty())
        .collect();
    let mut counted = 0usize;
    let mut active = None;
    for id in &ids {
        let mut answering = blocks
            .iter()
            .filter(|block| property(block, "Id") == Some(*id));
        let (Some(block), None) = (answering.next(), answering.next()) else {
            return None;
        };
        let get = |name: &str| property(block, name).unwrap_or_default();
        let wayland = match get("Type") {
            "wayland" => true,
            "x11" => false,
            _ => continue,
        };
        if get("Remote") != "no" || get("Seat").is_empty() || get("State") == "closing" {
            continue;
        }
        counted += 1;
        if get("State") == "active" {
            active = Some(Session {
                wayland,
                locked: get("LockedHint") == "yes",
                display: get("Display").to_owned(),
            });
        }
    }
    (counted == 1).then_some(active).flatten()
}

/// Step 1: the user manager's imported names, if their display connects. An
/// x11 session never takes the manager's `WAYLAND_DISPLAY` (a nested or
/// stale compositor's — #647's review, F6): its socket is not checked and
/// the name is not passed on. And its `DISPLAY` must name the session's own
/// display (D7), else step 2 resolves it.
fn step_one(probe: &Probe, session: &Session) -> Option<Display> {
    let env = run(&probe.systemctl, &["--user", "show-environment"], probe)?;
    let imported = |name: &str| {
        property(&env, name)
            .filter(|v| !v.is_empty())
            .filter(|_| session.wayland || name != "WAYLAND_DISPLAY")
    };
    if let Some(wayland) = imported("WAYLAND_DISPLAY") {
        // A wayland session's `WAYLAND_DISPLAY` has no logind tie (its
        // `Display` is empty, G10), so the manager's name is taken only when
        // step 2 would find the same socket: a bare `wayland-N` — never a
        // path, never under another runtime dir — that is the ONE live one.
        // A second live compositor (a headless one a VNC server draws, which
        // imported its name into the manager) is ambiguity, never a guess
        // (gortyn/7 secreview S3).
        let bare = wayland
            .strip_prefix("wayland-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !bare || one_live_wayland(probe)? != wayland {
            return None;
        }
    } else {
        let socket = x11_socket(probe, imported("DISPLAY")?)?;
        // An x11 session's prompt draws on THAT session's display: a live
        // `DISPLAY` the manager imported for another (a stale import, a
        // nested Xephyr) is not it (#647's delta review, D7).
        if !session.wayland && x11_socket(probe, &session.display) != Some(socket.clone()) {
            return None;
        }
        if !connects(&socket) {
            return None;
        }
    }
    let mut vars: Vec<(&'static str, String)> = STEP_ONE_NAMES
        .iter()
        .filter_map(|name| Some((*name, imported(name)?.to_owned())))
        .collect();
    vars.push(("XDG_RUNTIME_DIR", path_string(&probe.runtime_dir)?));
    Some(Display { step: 1, vars })
}

/// The ONE `wayland-*` socket under the runtime dir that connects, by name;
/// none, or two live, is `None`.
fn one_live_wayland(probe: &Probe) -> Option<String> {
    let mut live = std::fs::read_dir(&probe.runtime_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("wayland-") && !name.ends_with(".lock"))
        .filter(|name| connects(&probe.runtime_dir.join(name)));
    let one = live.next()?;
    live.next().is_none().then_some(one)
}

/// Step 2: the session's own display.
fn step_two(probe: &Probe, session: &Session) -> Option<Display> {
    let runtime_dir = path_string(&probe.runtime_dir)?;
    let bus = format!("unix:path={runtime_dir}/bus");
    let found = if session.wayland {
        ("WAYLAND_DISPLAY", one_live_wayland(probe)?)
    } else {
        if !connects(&x11_socket(probe, &session.display)?) {
            return None;
        }
        ("DISPLAY", session.display.clone())
    };
    Some(Display {
        step: 2,
        vars: vec![
            found,
            ("XDG_RUNTIME_DIR", runtime_dir),
            ("DBUS_SESSION_BUS_ADDRESS", bus),
        ],
    })
}

/// `:N` or `:N.S` → `<x11 dir>/XN`; anything else (a TCP display) is none.
fn x11_socket(probe: &Probe, display: &str) -> Option<PathBuf> {
    let number = display.strip_prefix(':')?.split('.').next()?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| probe.x11_socket_dir.join(format!("X{number}")))
}

/// "The socket connects" (decision 6): a live listener accepts into its
/// backlog at once and a dead name refuses at once. A wedged owner with a
/// full backlog could block here; proxd's deadline bounds it, before
/// `ready`, with nothing spent.
fn connects(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

fn path_string(path: &Path) -> Option<String> {
    path.to_str().map(str::to_owned)
}

/// `Name=value` from `systemctl show`-style output.
fn property<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// Run `program args…` with the C locale and nothing else of the helper's
/// environment but the runtime dir (`systemctl --user` finds its manager
/// through it); its stdout if it exits 0 within [`CALL_TIMEOUT`] with at most
/// [`MAX_OUTPUT_BYTES`], else `None`.
fn run(program: &Path, args: &[&str], probe: &Probe) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("LC_ALL", "C")
        .env("XDG_RUNTIME_DIR", &probe.runtime_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout
            .take(MAX_OUTPUT_BYTES as u64 + 1)
            .read_to_end(&mut out);
        read.ok()
            .filter(|_| out.len() <= MAX_OUTPUT_BYTES)
            .map(|_| out)
    });
    let deadline = Instant::now() + CALL_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => break None,
        }
    };
    if !status.is_some_and(|s| s.success()) {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    String::from_utf8(reader.join().ok()??).ok()
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
