// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos-approval` runner (gortyn/phase-6, P6-1): spawn the helper,
//! read its readiness, hand it the request, read its one answer.
//!
//! **The protocol** (one operation per process, lines on stdin/stdout, the
//! helper's stderr discarded):
//!
//! ```text
//! helper → proxenos-approval/1                  the version line, first
//! helper → ready | failed <kind>                BEFORE the request is read:
//!                                               a fault here spends nothing
//! proxd  → <request, lowercase hex>
//! proxd  → <sheet text, one UTF-8 line>
//! helper → ok <signature, 128 lowercase hex> | declined | failed <kind>
//! ```
//!
//! **What this module decides, and what it leaves.** It maps every helper
//! behaviour to exactly one outcome per phase ([`Readiness`], [`Answer`]):
//! a malformed, oversize, partial or wrong-version line, a `failed` kind the
//! helper may not report, an exit or a kill with no answer, and a spawn that
//! fails are all [`FactorFailure::HelperUnavailable`]. The deadline is checked
//! BEFORE the answer (Q03's order, deadline then answer; the caller adds
//! withdrawal above both), and a helper the runner ends itself — the deadline,
//! or the caller dropping the future — is [`Readiness::DeadlinePassed`] /
//! [`Answer::DeadlinePassed`] or no outcome at all, never a failure. The
//! signature's VERIFY is the caller's (`FactorPublicKey::verify`, pure), and so
//! are the spend, the audit fields and the posture: the ask's lifecycle is
//! gortyn/6.4b's.
//!
//! **Where the helper is.** One per factor kind ([`helper_file_name`]), beside
//! proxd's RESOLVED executable, resolved once at startup ([`resolve_helpers`])
//! — never from a flag, an environment variable or `PATH`, so no production
//! path can reach a test helper, and a later swap of selfhost's `current` link
//! cannot pair this proxd with another build's helper. Today macOS has one,
//! `proxenos-approval`, serving both Mac kinds (gortyn/7.2b), and Linux the
//! YubiKey kind's (`proxenos-factor`, gortyn/7.2a). The `sign <factor file>`
//! line is the same for every kind: the file names its own kind.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use proxenos_grants::approval::{
    APPROVAL_SIGNATURE_LEN, ApprovalRequest, FACTOR_KINDS, FactorFailure, FactorKind,
};
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::Instant;

use super::{Helpers, decode_lower_hex, encode_lower_hex};

/// The Mac helper's file name, in every channel: the sheet names the helper by
/// its executable FILE name ("proxenos-approval is trying to …", 6.0 G1), so a
/// stamp never goes into it.
pub(crate) const HELPER_FILE_NAME: &str = "proxenos-approval";

/// The Linux YubiKey PIV helper's file name (gortyn/phase-7, decision 3): the
/// `proxenos-factor` crate's binary.
pub(crate) const LINUX_FACTOR_HELPER_FILE_NAME: &str = "proxenos-factor";

/// The helper's first line.
pub(crate) const PROTOCOL_VERSION_LINE: &str = "proxenos-approval/1";

/// The environment variable that carries proxd's pid to the helper it
/// spawns, so the helper can tell proxd is gone and end itself and its
/// process group (the Linux helper's `parent_watch.rs`, #647's delta review,
/// D5/D6; the Mac helper's `ParentWatch.swift`, the gortyn/phase-7 security
/// review's S5 — both read this same name). The helper leads its own group
/// (`process_group(0)` below), so on a Mac launchd's kill of the job's process
/// group, when proxd dies abruptly, no longer reaches it. Not part of the line
/// protocol: a hand run passes none and is never watched.
pub(crate) const PARENT_PID_ENV: &str = "PROXENOS_APPROVAL_PARENT_PID";

/// The longest line the helper may write, newline excluded. The longest legal
/// line is `ok ` + 128 hex (131 bytes).
pub(crate) const MAX_HELPER_LINE_BYTES: usize = 256;

/// The longest sheet text proxd hands the helper, in bytes. macOS shows at
/// most 512 characters of the reason (6.0, G1); the rendering rule that keeps
/// the allowance inside those is the sheet's own (P6-24). This cap is the
/// framing's.
pub(crate) const MAX_SHEET_TEXT_BYTES: usize = 2048;

/// A platform proxd runs on, so the helper map is evaluable for every
/// platform from any one lane (the staged-map table checks all three).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    Macos,
    Linux,
    Windows,
}

impl Platform {
    pub(crate) const ALL: [Self; 3] = [Self::Macos, Self::Linux, Self::Windows];

    /// The platform this proxd was built for.
    pub(crate) const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::Macos
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };
}

/// The helper file that serves `kind` on `platform`, or `None` where none
/// does (decision 3). gortyn/7.1 STAGED the map: `yubikey_piv` gets a helper
/// on a platform only once one there can SERVE an ask — Linux's
/// `proxenos-factor` since gortyn/7.2a, with its PIN prompt and live-session
/// check; macOS's `proxenos-approval` (both kinds, one binary) since 7.2b
/// taught the Swift helper format 2. Mapped earlier, a seat with a format-2
/// file would spawn a helper that cannot serve it — a row and a backoff step
/// per ask — where an unserved kind asks nothing (P7-5; #643's review, the
/// operator's ruling 2026-10-14).
pub(crate) fn helper_file_name_on(kind: FactorKind, platform: Platform) -> Option<&'static str> {
    match (kind, platform) {
        (FactorKind::MacosSecureEnclave, Platform::Macos) => Some(HELPER_FILE_NAME),
        (FactorKind::MacosSecureEnclave, Platform::Linux | Platform::Windows) => None,
        (FactorKind::YubikeyPiv, Platform::Macos) => Some(HELPER_FILE_NAME),
        (FactorKind::YubikeyPiv, Platform::Linux) => Some(LINUX_FACTOR_HELPER_FILE_NAME),
        (FactorKind::YubikeyPiv, Platform::Windows) => None,
    }
}

/// [`helper_file_name_on`] for this build's platform.
pub(crate) fn helper_file_name(kind: FactorKind) -> Option<&'static str> {
    helper_file_name_on(kind, Platform::CURRENT)
}

/// Where proxd expects a helper, given its own executable path RESOLVED
/// (symlinks followed): the same directory, `file_name`. One rule for every
/// channel — the app's `Contents/MacOS/`, a bundle's root, selfhost's
/// per-build directory, a dev build's `target/<profile>/`.
pub(crate) fn helper_beside(resolved_exe: &Path, file_name: &str) -> Option<PathBuf> {
    Some(resolved_exe.parent()?.join(file_name))
}

/// Every kind's helper beside `resolved_exe`, for the kinds this platform has
/// one for. Existence is NOT checked: a mapped helper missing from disk is
/// `helper_unavailable` at the ask, as in phase-6 (Q10), never a silent "no
/// factor".
pub(crate) fn helpers_beside(resolved_exe: &Path) -> Helpers {
    let by_kind = FACTOR_KINDS
        .iter()
        .filter_map(|kind| {
            let path = helper_beside(resolved_exe, helper_file_name(*kind)?)?;
            Some((*kind, path))
        })
        .collect();
    Helpers { by_kind }
}

/// The helpers for this process. Call ONCE at startup and keep the answer:
/// re-resolving later would follow a swapped `current` link to a newer
/// build's helpers. An unresolvable executable is no helper at all.
pub(crate) fn resolve_helpers() -> Helpers {
    std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .map(|exe| helpers_beside(&exe))
        .unwrap_or_default()
}

/// The sheet text, checked to be ONE line the helper can read: non-empty, at
/// most [`MAX_SHEET_TEXT_BYTES`], and no control character (so no newline can
/// split it into a second line). What the words say is the caller's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SheetText(String);

impl SheetText {
    pub(crate) fn new(text: &str) -> Option<Self> {
        let ok = !text.is_empty()
            && text.len() <= MAX_SHEET_TEXT_BYTES
            && !text.chars().any(char::is_control);
        ok.then(|| Self(text.to_owned()))
    }

    /// The text, for the sheet's tables.
    #[cfg(test)]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// The helper's first phase.
#[derive(Debug)]
pub(crate) enum Readiness {
    /// The helper can ask: its checks passed and it is waiting for the request.
    /// Boxed: the pending child's pipes and buffer dwarf the other variants.
    Ready(Box<PendingAsk>),
    /// It cannot ask, and nothing was shown. The daemon's malformed-helper
    /// verdicts land here too, as [`FactorFailure::HelperUnavailable`].
    Failed(FactorFailure),
    /// The deadline passed first; the helper is killed.
    DeadlinePassed,
}

/// The helper's second phase: its one answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// `ok`: a signature, NOT yet verified — the caller verifies it against the
    /// enrolled key over the request it built (`signature_invalid` if not).
    Signed([u8; APPROVAL_SIGNATURE_LEN]),
    /// The human cancelled the sheet.
    Declined,
    /// The factor failed after `ready`, or the helper misbehaved.
    Failed(FactorFailure),
    /// The deadline passed before an answer was read; the helper is killed.
    DeadlinePassed,
}

/// A helper that answered `ready` and is waiting for the request. Dropping it
/// kills the helper (`kill_on_drop`), which dismisses its sheet (6.0, G4:
/// within 60 ms) — the withdrawal path is simply the caller's drop — and
/// with it every process the helper started ([`HelperGroup`]).
#[derive(Debug)]
pub(crate) struct PendingAsk {
    // Declared before the child, so it drops first: the group is killed
    // while the helper is still unreaped and its pid still names the group.
    _group: HelperGroup,
    _child: Child,
    // Struct fields drop in declaration order: observe AFTER the owned
    // child, not merely at a checkpoint before its destruction (SC-Q02).
    #[cfg(test)]
    after_child_drop: AfterChildDrop,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

#[cfg(test)]
#[derive(Default)]
struct AfterChildDrop(Option<Box<dyn FnOnce() + Send>>);

#[cfg(test)]
impl std::fmt::Debug for AfterChildDrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("AfterChildDrop")
            .field(&self.0.is_some())
            .finish()
    }
}

#[cfg(test)]
impl Drop for AfterChildDrop {
    fn drop(&mut self) {
        if let Some(observe) = self.0.take() {
            observe();
        }
    }
}

/// The helper's own process group, killed on drop (gortyn/7.2a, an operator
/// ruling 2026-10-14). `kill_on_drop` ends only the helper; a PIN prompt it
/// started (Linux askpass or pinentry) would outlive a deadline kill and stay
/// on the desktop, taking a PIN that goes nowhere. The helper is spawned
/// leading its own group, so killing the group ends the prompt with it.
///
/// Safe against pid reuse: the group is killed BEFORE the child handle drops,
/// and nothing here reaps the helper earlier (no `wait`), so its pid — the
/// group's id — stays reserved, as a zombie at worst, until then.
#[derive(Debug)]
struct HelperGroup(Option<rustix::process::Pid>);

impl HelperGroup {
    fn of(child: &Child) -> Self {
        Self(
            child
                .id()
                .and_then(|id| i32::try_from(id).ok())
                .and_then(rustix::process::Pid::from_raw),
        )
    }
}

impl Drop for HelperGroup {
    fn drop(&mut self) {
        if let Some(group) = self.0 {
            // ESRCH (the group already gone) is the common case after an
            // answer; nothing to do about any error at a drop.
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
}

/// Spawn `<helper> sign <factor_file>` and read its readiness, with the
/// deadline taking precedence over a line that arrives with it.
///
/// `helper` must be absolute: the runner never searches `PATH`.
pub(crate) async fn start_sign(helper: &Path, factor_file: &Path, deadline: Instant) -> Readiness {
    // An already-due deadline is checked on the clock, not left to the timer:
    // tokio's timer has millisecond granularity, so a due `sleep_until` can
    // lose its first poll to a line that is already there.
    if Instant::now() >= deadline {
        return Readiness::DeadlinePassed;
    }
    if !helper.is_absolute() {
        return Readiness::Failed(FactorFailure::HelperUnavailable);
    }
    let spawned = Command::new(helper)
        .arg("sign")
        .arg(factor_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // P6-1: the helper writes nothing to stderr, and whatever it might
        // write is not the protocol. Discarded, never piped: a pipe nobody
        // drains would block a chatty helper.
        .stderr(Stdio::null())
        .env(PARENT_PID_ENV, std::process::id().to_string())
        // The helper leads its own process group, so [`HelperGroup`] can end
        // whatever it started (a PIN prompt) with it.
        .process_group(0)
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = spawned else {
        return Readiness::Failed(FactorFailure::HelperUnavailable);
    };
    // Declared after the child, so on every early return below it drops
    // first (locals drop in reverse order): the group dies with the helper.
    let group = HelperGroup::of(&child);
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Readiness::Failed(FactorFailure::HelperUnavailable);
    };
    let mut stdout = BufReader::new(stdout);
    let phase = async {
        match read_line(&mut stdout).await {
            Some(line) if line == PROTOCOL_VERSION_LINE => {}
            _ => return Err(FactorFailure::HelperUnavailable),
        }
        match read_line(&mut stdout).await.as_deref() {
            Some("ready") => Ok(()),
            Some(line) => Err(parse_failed(line).unwrap_or(FactorFailure::HelperUnavailable)),
            None => Err(FactorFailure::HelperUnavailable),
        }
    };
    let result = tokio::select! {
        biased;
        () = tokio::time::sleep_until(deadline) => return Readiness::DeadlinePassed,
        result = phase => result,
    };
    match result {
        Ok(()) => Readiness::Ready(Box::new(PendingAsk {
            _group: group,
            _child: child,
            #[cfg(test)]
            after_child_drop: AfterChildDrop::default(),
            stdin,
            stdout,
        })),
        Err(failure) => Readiness::Failed(failure),
    }
}

impl PendingAsk {
    #[cfg(test)]
    pub(crate) fn with_child_drop_observer(
        mut self: Box<Self>,
        observe: Option<Box<dyn FnOnce() + Send>>,
    ) -> Box<Self> {
        self.after_child_drop = AfterChildDrop(observe);
        self
    }

    /// Hand the helper the request and the sheet text, and read its one
    /// answer — the deadline first, then the answer (Q03). The answer line is
    /// the point of no return: once this returns an [`Answer`] other than
    /// [`Answer::DeadlinePassed`], the caller alone decides what it means.
    pub(crate) async fn ask(
        mut self,
        request: &ApprovalRequest,
        sheet: &SheetText,
        deadline: Instant,
    ) -> Answer {
        if Instant::now() >= deadline {
            return Answer::DeadlinePassed;
        }
        let phase = async {
            let lines = format!("{}\n{}\n", encode_lower_hex(request.as_bytes()), sheet.0);
            // A write to a helper that has gone is its failure, not a hang.
            if self.stdin.write_all(lines.as_bytes()).await.is_err()
                || self.stdin.flush().await.is_err()
            {
                return Answer::Failed(FactorFailure::HelperUnavailable);
            }
            match read_line(&mut self.stdout).await {
                Some(line) => parse_answer(&line),
                None => Answer::Failed(FactorFailure::HelperUnavailable),
            }
        };
        tokio::select! {
            biased;
            () = tokio::time::sleep_until(deadline) => Answer::DeadlinePassed,
            answer = phase => answer,
        }
    }
}

/// One complete UTF-8 line of at most [`MAX_HELPER_LINE_BYTES`], or `None`:
/// EOF, a partial last line, an oversize line (refused as soon as it passes the
/// cap, so an endless line costs a bounded read), a read error, or invalid
/// UTF-8. No partial line is ever returned; every caller then matches exact
/// tokens, so any other byte is simply not a token.
async fn read_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> Option<String> {
    let mut line = Vec::new();
    loop {
        let buf = reader.fill_buf().await.ok()?;
        if buf.is_empty() {
            return None;
        }
        let (chunk, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (&buf[..i], Some(i + 1)),
            None => (buf, None),
        };
        if line.len() + chunk.len() > MAX_HELPER_LINE_BYTES {
            return None;
        }
        line.extend_from_slice(chunk);
        let used = done.unwrap_or(buf.len());
        reader.consume(used);
        if done.is_some() {
            break;
        }
    }
    String::from_utf8(line).ok()
}

/// `failed <kind>` with a kind the helper may report, or `None`.
fn parse_failed(line: &str) -> Option<FactorFailure> {
    FactorFailure::from_helper(line.strip_prefix("failed ")?)
}

fn parse_answer(line: &str) -> Answer {
    if line == "declined" {
        return Answer::Declined;
    }
    if let Some(hex) = line.strip_prefix("ok ") {
        return match decode_lower_hex(hex)
            .and_then(|b| <[u8; APPROVAL_SIGNATURE_LEN]>::try_from(b).ok())
        {
            Some(signature) => Answer::Signed(signature),
            None => Answer::Failed(FactorFailure::HelperUnavailable),
        };
    }
    Answer::Failed(parse_failed(line).unwrap_or(FactorFailure::HelperUnavailable))
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
