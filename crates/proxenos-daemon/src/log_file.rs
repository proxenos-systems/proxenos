// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's log in a file it keeps under a limit itself
//! (`--log-file` / `PROXENOS_LOG_FILE`; owed release-readiness/t13/208).
//!
//! launchd opens a log file but never limits it, so the macOS app's
//! LaunchAgent names the file here instead. At most two files: the log, and
//! the older half beside it (`proxd.log.1`). A third, `proxd.last-error.log`,
//! holds the one error that last ended the daemon, because a start can fail
//! before the log is up, or that kept the log from opening.
//!
//! The log never stops the daemon, with one exception on Windows, which the
//! help of `--log-file` names: what cannot be written is dropped. On a full
//! disk that can be the rest of a line, and the next line then follows the
//! piece.

use std::borrow::Cow;
use std::cell::Cell;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Write as _};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

/// The most each of the two files holds (rr-app-daemon-log-1).
pub const LIMIT: usize = 25 * 1024 * 1024;

/// The most of one error that is kept.
const LAST_ERROR_LIMIT: usize = 64 * 1024;

/// Where [`keep_last_error`] writes; set by [`keep_errors`].
static LAST_ERROR: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    /// This thread is inside the writer, so it may hold the writer's lock.
    static WRITING: Cell<bool> = const { Cell::new(false) };
}

/// A log file that never grows past its limit. Shared by every thread that
/// logs, one line at a time.
pub struct LogFile {
    files: Mutex<Files>,
    /// The process that opened it: see the `Write` below.
    process: u32,
}

struct Files {
    path: PathBuf,
    older: PathBuf,
    limit: usize,
    /// The open file and its [`file_id`]; `None` after a failure.
    open: Option<(File, (u64, u64))>,
}

impl LogFile {
    /// Go on in the file at `path`, or make it (and its folder).
    pub fn open(path: &Path, limit: usize) -> io::Result<Self> {
        let mut older = path.as_os_str().to_owned();
        older.push(".1");
        let mut files = Files {
            path: path.to_owned(),
            older: older.into(),
            limit,
            open: None,
        };
        files.reopen()?;
        Ok(Self {
            files: Mutex::new(files),
            process: std::process::id(),
        })
    }

    /// Run `work` under the lock, with this thread marked for the panic hook.
    /// A lock an earlier panic poisoned is taken all the same: the next line
    /// looks at the file afresh, so there is no broken state to protect.
    fn with_files<T>(&self, work: impl FnOnce(&mut Files) -> T) -> T {
        let _mark = WritingMark::set();
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        work(&mut files)
    }
}

/// `tracing_subscriber` hands over each line whole, in one write.
///
/// A forked child's line goes to stderr, which needs no lock. On Linux
/// libcontainer clones proxd to make a container, and logs in the clone: there
/// a thread that was not cloned may hold the lock for ever, and the path may
/// lead into the sandbox. Some of those lines are the only word of why a
/// container ended, a failed `execvp` for one. macOS and Windows clone nothing.
/// A limit: where proxd itself is PID 1 in a container, the clone can have the
/// same number and is not told apart.
impl io::Write for &LogFile {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if std::process::id() == self.process {
            self.with_files(|files| files.write_line(line));
        } else {
            // Not through std's `Stderr`: that has a lock of its own.
            #[cfg(unix)]
            let _ = rustix::io::write(io::stderr(), line);
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Files {
    fn write_line(&mut self, line: &[u8]) {
        let line = if line.len() > self.limit {
            let mut start = cut(line, self.limit.saturating_sub(1)).to_vec();
            start.push(b'\n');
            Cow::Owned(start)
        } else {
            Cow::Borrowed(line)
        };
        let len = self.len_at_path().or_else(|| {
            self.reopen().ok()?;
            // Not the path again: on a file system without lasting file
            // numbers it would never match, and no length would be checked.
            let (file, _) = self.open.as_ref()?;
            Some(file.metadata().ok()?.len())
        });
        // After a failure this line is dropped, and the next one tries again.
        let Some(len) = len else { return };
        if len + line.len() as u64 > self.limit as u64 {
            self.rotate();
        }
        if let Some((file, _)) = &mut self.open {
            let _ = file.write_all(&line);
        }
    }

    /// The length of the open file, if the path still leads to it. Unix
    /// reports no error on a file someone deleted or moved: it would go on
    /// taking lines nobody can read. Where [`file_id`] can't tell a replaced
    /// file, the longer of the two counts, so neither passes the limit.
    fn len_at_path(&self) -> Option<u64> {
        let (file, id) = self.open.as_ref()?;
        let at_path = std::fs::metadata(&self.path).ok()?;
        let open = file.metadata().ok()?;
        (file_id(&at_path) == *id).then(|| at_path.len().max(open.len()))
    }

    fn reopen(&mut self) -> io::Result<()> {
        self.open = None;
        prepare(&self.path)?;
        let file = private().append(true).create(true).open(&self.path)?;
        let id = file_id(&file.metadata()?);
        self.open = Some((file, id));
        Ok(())
    }

    /// Move the file over the older one and begin a new one. If it cannot be
    /// moved it is emptied instead: older lines are lost, the limit holds. A
    /// file that was over the limit before proxd opened it is moved whole.
    fn rotate(&mut self) {
        self.open = None;
        // Where both names are links to one file, POSIX has the rename do
        // nothing and report success: the file is still at the path.
        let moved = std::fs::rename(&self.path, &self.older).is_ok() && !self.path.exists();
        if !moved
            && OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&self.path)
                .is_err()
        {
            return;
        }
        let _ = self.reopen();
    }
}

/// [`WRITING`] for as long as it lives. The panic hook runs before the unwind
/// that drops it, so the hook still sees the mark.
struct WritingMark;

impl WritingMark {
    fn set() -> Self {
        WRITING.set(true);
        Self
    }
}

impl Drop for WritingMark {
    fn drop(&mut self) {
        WRITING.set(false);
    }
}

/// From here on, an error or a panic that ends the daemon is kept beside the
/// log at `path`, and every panic is logged. Called on the main thread.
pub fn keep_errors(path: &Path) {
    let last_error = path.with_extension("last-error.log");
    log_panics(last_error.clone());
    let _ = LAST_ERROR.set(last_error);
}

/// Keep the error the daemon ends with, or the one that kept its log from
/// opening, if [`keep_errors`] ran.
pub fn keep_last_error(error: &anyhow::Error) {
    if let Some(path) = LAST_ERROR.get() {
        write_last_error(path, &format!("{error:?}"));
    }
}

/// Log each panic, then run the hook that was there (it prints to stderr). A
/// panic on this thread, the main one, ends the daemon, so it is also kept in
/// `last_error`; a panic in a task is not.
fn log_panics(last_error: PathBuf) {
    let main_thread = std::thread::current().id();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic: &PanicHookInfo<'_>| {
        // A panic inside the writer still holds its lock: logging it would
        // wait for this same thread for ever.
        if !WRITING.get() {
            tracing::error!("{panic}");
        }
        if std::thread::current().id() == main_thread {
            write_last_error(&last_error, &panic.to_string());
        }
        usual(panic);
    }));
}

/// One error, over the last one, so a restart loop cannot grow the file.
fn write_last_error(path: &Path, error: &str) {
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let version = env!("CARGO_PKG_VERSION");
    let text = format!("{now} proxd {version}:\n{error}\n");
    // Best effort: the error is on stderr or stdout too.
    let _ = prepare(path)
        .and_then(|()| private().write(true).create(true).truncate(true).open(path))
        .and_then(|mut file| file.write_all(cut(text.as_bytes(), LAST_ERROR_LIMIT)));
}

/// At most the first `max` bytes of UTF-8 `text`, never half a character.
fn cut(text: &[u8], max: usize) -> &[u8] {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && text[end] & 0b1100_0000 == 0b1000_0000 {
        end -= 1;
    }
    &text[..end]
}

/// The log names machines and addresses, so on Unix a file made here is
/// readable by this account only; one that is there already keeps its mode.
/// On Windows a new file takes its folder's access list.
fn private() -> OpenOptions {
    #[allow(unused_mut, reason = "the mode is set on Unix only")]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Make the folder of `path`, and refuse anything there but a plain file: to
/// open a pipe that nobody reads waits for ever.
fn prepare(path: &Path) -> io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|there| !there.is_file()) {
        return Err(io::Error::other("it is not a plain file"));
    }
    let Some(folder) = path.parent() else {
        return Ok(());
    };
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// Which file this is: the device and the inode.
#[cfg(unix)]
fn file_id(file: &Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt as _;
    (file.dev(), file.ino())
}

/// Elsewhere std names no file identity: a file at the path is taken for ours.
#[cfg(not(unix))]
fn file_id(_: &Metadata) -> (u64, u64) {
    (0, 0)
}

#[cfg(test)]
#[path = "log_file_tests.rs"]
mod tests;
