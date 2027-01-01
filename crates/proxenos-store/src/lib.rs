// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed persistence layer, migrations, and low-level helpers.
//!
//! Exposes:
//! - [`Store`] — wraps a [`sqlx::SqlitePool`], owns the state-dir lockfile,
//!   and applies the embedded migrations on open.
//! - [`StateLock`] — exclusive per-process lock on the state directory,
//!   backed by `flock(2)` on Unix.
//! - [`EarlyLock`] — the exclusion daemon startup, join and leave share,
//!   taken BESIDE the state directory before anything reads or changes it;
//!   [`prepare_state_dir`] and [`Store::open_prepared`] run under it.
//! - [`default_state_dir`] — resolves the canonical per-OS state directory.

#![deny(missing_docs)]

use sqlx::migrate::{Migration, MigrationSource, Migrator};
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};
use sqlx::{AssertSqlSafe, Connection, SqlSafeStr, SqlitePool};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Errors returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Could not derive a state directory from environment variables.
    #[error("could not resolve a home/state directory from the environment")]
    HomeDirNotFound,
    /// Another process already holds the lockfile for this state directory.
    #[error("state directory is already locked by another process")]
    AlreadyLocked,
    /// A lock file's name holds a symbolic link. proxd never follows one, so
    /// taking a lock cannot create or open a file somewhere else.
    #[error("lock file {path} is a symbolic link; proxd does not follow it: remove it")]
    LockIsALink {
        /// The lock file's path, as given.
        path: String,
    },
    /// Filesystem or OS I/O error.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// Underlying SQLite / sqlx error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Migration application error.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// Windows (gortyn/phase-8 review W44): the state directory, or a file
    /// in it the daemon trusts on open (`state.db`, its `-wal` / `-shm` /
    /// `-journal`, `config.toml`, `join.toml`), is not owner + SYSTEM only —
    /// the twin of the Unix `0700`/`0600`. Startup refuses rather than trust a
    /// store another account could have written.
    #[error(
        "{} is not in this daemon's custody: {found}. A Windows state directory must be \
         owned by this daemon's account ({account}) and grant exactly that account and \
         SYSTEM (S-1-5-18), nothing else (BUILTIN\\Administrators included), by a \
         protected DACL whose two entries files and subfolders inherit; proxd sets that on \
         a directory it creates. Migrate this one by hand: make {account} its owner and \
         replace its DACL with a protected one granting {account} and SYSTEM full control, \
         inherited by files and subfolders (icacls \"<dir>\" /setowner *{account}, then \
         icacls \"<dir>\" /inheritance:r /grant:r \"*{account}:(OI)(CI)F\" \
         \"*S-1-5-18:(OI)(CI)F\"), \
         then check that the directory, state.db, its -wal, -shm and -journal files, \
         config.toml and join.toml carry no other entry. Refusing to start on a store \
         another account could have written.",
        path.display()
    )]
    Custody {
        /// The directory or file that failed.
        path: PathBuf,
        /// The offending entry, e.g. `its DACL grants BUILTIN\Administrators (S-1-5-32-544)`.
        found: String,
        /// The daemon's account SID.
        account: String,
    },
    /// macOS (owed release-readiness/t9/110): the state directory carries an
    /// extended access entry that ALLOWS access, its own or inherited. Such
    /// an entry grants access in addition to the `0700` mode (acl(3)), and
    /// files created in the directory may inherit it, so startup refuses.
    /// Deny entries pass (macOS puts one on home folders).
    #[cfg(target_os = "macos")]
    #[error(
        "state directory {} carries an extended access entry allowing access its mode does \
         not show; refusing to start on a store another user could reach. Remove the \
         entries of the directory and of everything in it: chmod -R -N '{}'",
        path.display(),
        path.display()
    )]
    ExtendedAllowEntry {
        /// The state directory.
        path: PathBuf,
    },
}

/// Exclusive lock on a state directory.
///
/// Dropping the value releases the lock. The lock is backed by `flock(2)` on
/// Unix and an exclusive (`share_mode(0)`) file open on Windows — in both cases
/// the lock is released when the held handle closes on drop.
pub struct StateLock {
    _file: std::fs::File,
}

impl StateLock {
    /// Acquire an exclusive non-blocking lock on `<state_dir>/daemon.lock`.
    ///
    /// Returns [`StoreError::AlreadyLocked`] if another process already
    /// holds the lock.
    pub fn acquire(state_dir: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            _file: lock_exclusive(&state_dir.join("daemon.lock"))?,
        })
    }

    /// Whether someone holds the lock on `state_dir` now: a running proxd, or a
    /// join or leave at work there. An error is no answer. That is also a link at
    /// the lock's name ([`StoreError::LockIsALink`]), except one placed after the
    /// look at it, which is followed (owed release-readiness/t9/61).
    ///
    /// It opens an EXISTING lock file only and creates nothing, for read, sharing
    /// everything: the holder's `share_mode(0)` open makes that fail with
    /// `ERROR_SHARING_VIOLATION`, exactly as [`Self::acquire`] reads it. While it
    /// has a free lock's file open, a proxd that starts on `state_dir` is refused.
    #[cfg(windows)]
    pub fn is_held(state_dir: &Path) -> Result<bool, StoreError> {
        // ERROR_FILE_NOT_FOUND and ERROR_PATH_NOT_FOUND. `ErrorKind::NotFound` also
        // covers a network drive that does not answer, and that says nothing.
        let absent = |e: &std::io::Error| matches!(e.raw_os_error(), Some(2 | 3));
        let path = state_dir.join("daemon.lock");
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StoreError::LockIsALink {
                    path: path.display().to_string(),
                });
            }
            Err(e) if absent(&e) => return Ok(false),
            Err(e) => return Err(StoreError::Io(e)),
            Ok(_) => {}
        }
        match std::fs::OpenOptions::new().read(true).open(&path) {
            Ok(_) => Ok(false),
            Err(e) if e.raw_os_error() == Some(32) => Ok(true),
            Err(e) if absent(&e) => Ok(false),
            Err(e) => Err(StoreError::Io(e)),
        }
    }
}

/// Open (creating if absent) and exclusively lock `lock_path`, non-blocking:
/// [`StoreError::AlreadyLocked`] if another holder has it. The ONE mechanism
/// both [`StateLock`] and [`EarlyLock`] use, so the two can never disagree
/// about what "held" means on a platform.
fn lock_exclusive(lock_path: &Path) -> Result<std::fs::File, StoreError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // `O_NOFOLLOW`: a link at the lock's name fails the open itself
        // (`ELOOP`), atomically, rather than creating or locking its target.
        let file = match std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(lock_path)
        {
            Ok(file) => file,
            Err(e) if e.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) => {
                return Err(StoreError::LockIsALink {
                    path: lock_path.display().to_string(),
                });
            }
            Err(e) => return Err(StoreError::Io(e)),
        };
        use rustix::fs::{FlockOperation, flock};
        use std::os::fd::AsFd;
        match flock(file.as_fd(), FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(file),
            Err(e) => {
                let io_err = std::io::Error::from(e);
                if io_err.kind() == std::io::ErrorKind::WouldBlock {
                    Err(StoreError::AlreadyLocked)
                } else {
                    Err(StoreError::Io(io_err))
                }
            }
        }
    }

    // Windows (v1.0/phase-12 M12.3): exclusive `share_mode(0)` open is the safe
    // std analogue of the Unix `flock` — while this handle is held, any other
    // opener (a second daemon) fails with `ERROR_SHARING_VIOLATION` (os error
    // 32), and dropping the handle releases the lock. No `unsafe`, no
    // `windows-sys` dependency. (Discovered enabling the M12.3 Windows backend
    // tests, which open a real tempdir-backed `Store` via the canonical
    // `Store::open` path.)
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No no-follow open in std here: a link at the lock's name is judged
        // first and refused, and only "absent" passes unjudged (a lookup that
        // fails otherwise refuses, rather than an open that would follow a
        // link). A link placed between this look and the open is the
        // same-user race owed release-readiness/t9/61 records.
        match std::fs::symlink_metadata(lock_path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StoreError::LockIsALink {
                    path: lock_path.display().to_string(),
                });
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(StoreError::Io(e)),
            _ => {}
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .share_mode(0)
            .open(lock_path)
        {
            Ok(file) => Ok(file),
            Err(e) if e.raw_os_error() == Some(32) => Err(StoreError::AlreadyLocked),
            Err(e) => Err(StoreError::Io(e)),
        }
    }
}

/// The exclusion daemon startup, `proxd join` and `proxd leave` share over
/// one state directory (the join ceremony's base contract, choice E1;
/// rr-join-j2-plan-1 picked its form, "P").
///
/// It is a lock file BESIDE the state directory,
/// `<parent>/.<state dir name>.proxd-lock`, so it is held before anything in
/// the state directory is read or changed: the directory's creation, its
/// `0700` mode, the Windows custody judgment and adoption, `daemon.lock`,
/// `config.toml` and the trust files all come after it. Taking it creates at
/// most the lock file itself and any missing ANCESTORS of the state
/// directory (never the state directory). The mechanism is [`StateLock`]'s.
///
/// The parent and, when the state directory exists, the directory itself are
/// canonicalized first, so two spellings of one directory (a symlink, a
/// relative path, `/var` and `/private/var`) take one lock.
///
/// The file is never deleted: deleting a lock file other processes may have
/// open lets two holders in. It holds no data. An account that cannot write
/// the parent cannot take it, and startup then refuses (fail-closed).
///
/// A daemon built before this lock takes only `daemon.lock` (inside
/// [`Store::open`]): join and leave take that too, so they still refuse
/// against an older daemon that is running, but an older daemon started
/// DURING a join reads its config and prepares the directory before it
/// reaches `daemon.lock`. Stop an older daemon first and keep it stopped.
pub struct EarlyLock {
    _file: std::fs::File,
    path: PathBuf,
    state_dir: PathBuf,
}

impl EarlyLock {
    /// Take the early lock for `state_dir`, non-blocking:
    /// [`StoreError::AlreadyLocked`] when daemon startup, a join or a leave
    /// holds it, before anything is created in or beside the state directory
    /// beyond what the type docs name.
    pub fn acquire(state_dir: &Path) -> Result<Self, StoreError> {
        let path = early_lock_path(state_dir)?;
        let file = lock_exclusive(&path)?;
        Ok(Self {
            _file: file,
            path,
            state_dir: state_dir.to_path_buf(),
        })
    }

    /// The lock file's path, for messages.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The state directory this lock guards, exactly as given to
    /// [`acquire`](Self::acquire).
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }
}

/// Where [`EarlyLock`] lives for `state_dir`: `<parent>/.<name>.proxd-lock`,
/// over the canonical directory when it exists, else over the canonical
/// parent (created if absent: an ancestor, never the state directory).
pub fn early_lock_path(state_dir: &Path) -> Result<PathBuf, StoreError> {
    let not_a_dir_name = || {
        StoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "state directory {} has no parent directory and name to place its lock beside",
                state_dir.display()
            ),
        ))
    };
    let absolute = std::path::absolute(state_dir)?;
    let (parent, name) = match std::fs::canonicalize(&absolute) {
        Ok(real) => (
            real.parent().ok_or_else(not_a_dir_name)?.to_path_buf(),
            real.file_name().ok_or_else(not_a_dir_name)?.to_os_string(),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let parent = absolute.parent().ok_or_else(not_a_dir_name)?;
            let name = absolute.file_name().ok_or_else(not_a_dir_name)?;
            std::fs::create_dir_all(parent)?;
            (std::fs::canonicalize(parent)?, name.to_os_string())
        }
        Err(e) => return Err(e.into()),
    };
    let mut lock_name = std::ffi::OsString::from(".");
    lock_name.push(&name);
    lock_name.push(".proxd-lock");
    Ok(parent.join(lock_name))
}

/// Prepare the state directory under a held [`EarlyLock`]: exactly what
/// [`Store::open`] does before its own lock — create it (Unix: then mode
/// `0700`; Windows: create it in custody, or adopt an empty one, then judge
/// the directory and its trusted files). [`Store::open_prepared`] runs it at
/// the store open; join and leave run it before they read anything.
/// Idempotent. Taking the lock as an argument is the point: this preparation
/// is a mutation, and it may run only inside the exclusion.
pub fn prepare_state_dir(held: &EarlyLock) -> Result<Preparation, StoreError> {
    prepare_state_dir_unguarded(held.state_dir())
}

/// What [`prepare_state_dir`] did, for its caller to log: on Windows, whether
/// it took an empty directory into custody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "log() it once tracing is initialized"]
pub struct Preparation {
    adopted_empty_dir: bool,
}

impl Preparation {
    /// Log what the preparation did: on Windows, the one INFO line when it
    /// took an empty directory into custody; nothing otherwise.
    pub fn log(&self, state_dir: &Path) {
        if self.adopted_empty_dir {
            tracing::info!(
                state_dir = %state_dir.display(),
                "took an empty state directory into custody: owned by this account, \
                 granting only it and SYSTEM"
            );
        }
    }
}

fn prepare_state_dir_unguarded(state_dir: &Path) -> Result<Preparation, StoreError> {
    #[cfg(not(windows))]
    std::fs::create_dir_all(state_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(state_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    // The mode does not show an extended entry; judged before anything is
    // created in the directory, which would inherit an inheritable one.
    #[cfg(target_os = "macos")]
    if proxenos_ipc::has_extended_allow_entry(&std::fs::File::open(state_dir)?)? {
        return Err(StoreError::ExtendedAllowEntry {
            path: state_dir.to_path_buf(),
        });
    }
    // Before the lock file, the database or anything else is created in it.
    #[cfg(windows)]
    let adopted_empty_dir = windows_custody::prepare_state_dir(state_dir)?;
    #[cfg(not(windows))]
    let adopted_empty_dir = false;
    Ok(Preparation { adopted_empty_dir })
}

/// Resolve the canonical per-OS state directory for Proxenos.
///
/// - Linux: `$XDG_DATA_HOME/proxenos`, falling back to `$HOME/.local/share/proxenos`.
/// - macOS: `$HOME/Library/Application Support/proxenos`.
/// - Windows: `%LOCALAPPDATA%\proxenos`, falling back to `%APPDATA%\proxenos`.
pub fn default_state_dir() -> Result<PathBuf, StoreError> {
    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or(StoreError::HomeDirNotFound)?;
        Ok(base.join("proxenos"))
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").ok_or(StoreError::HomeDirNotFound)?;
        Ok(PathBuf::from(home).join("Library/Application Support/proxenos"))
    }

    #[cfg(windows)]
    {
        // The per-user roaming/local app-data root. `LOCALAPPDATA` is the
        // analog of `$XDG_DATA_HOME` (machine-local, not roamed); `APPDATA`
        // is the roaming fallback for the rare profile where the local
        // variant is unset.
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .ok_or(StoreError::HomeDirNotFound)?;
        Ok(base.join("proxenos"))
    }
}

// ---- Shared persistence helpers ---------------------------------------------
//
// Small primitives every per-crate `*Store` would otherwise re-inline: the
// canonical RFC 3339 `Z` timestamp encoding and the SQLite UNIQUE-violation
// predicate. They live here because every store crate already depends on
// `proxenos-store`. Callers wrap the (effectively unreachable) timestamp errors
// in their own error enum. New stores should reuse these rather than re-inlining
// `t.format(&Rfc3339)` or a hand-rolled unique-violation check.

/// Format an instant as RFC 3339 with the `Z` suffix.
///
/// The single source for the timestamp byte string Proxenos writes to every
/// `*_at` column. The audit hash commits to the exact same RFC 3339 `Z`
/// encoding (see `proxenos-audit`), so keeping one formatter here keeps a store
/// from drifting to a subtly different shape.
pub fn format_rfc3339(t: OffsetDateTime) -> Result<String, time::error::Format> {
    t.format(&Rfc3339)
}

/// Parse an RFC 3339 timestamp string — the inverse of [`format_rfc3339`].
pub fn parse_rfc3339(s: &str) -> Result<OffsetDateTime, time::error::Parse> {
    OffsetDateTime::parse(s, &Rfc3339)
}

/// The current UTC instant, formatted via [`format_rfc3339`].
pub fn now_rfc3339() -> Result<String, time::error::Format> {
    format_rfc3339(OffsetDateTime::now_utc())
}

/// The SQL to order or compare stored timestamps by, so that they sort as the
/// instants they name: `sql`, a column or a bound value, without its final `Z`.
///
/// [`format_rfc3339`] drops trailing zeros of the fraction, so the length of its
/// text varies, and `Z` sorts after every digit and after the point: `05Z` comes
/// after `05.9Z`. Without the `Z` the shorter text is a prefix of the longer one,
/// and a prefix sorts first (owed release-readiness/t13/174).
///
/// **Only for texts that end in `Z`,** on both sides of a comparison: a column
/// that this process fills from its own clock, such as `created_at`, `loaded_at`,
/// `started_at` or a credential handle's `expires_at`. [`format_rfc3339`] keeps
/// an offset that it is given, and the `expires_at` of a capability or a
/// credential can come from a client with one: parse those and compare them in
/// Rust.
pub fn time_sort_key(sql: &str) -> String {
    format!("rtrim({sql}, 'Z')")
}

/// True iff `err` is a SQLite `UNIQUE`-constraint violation — the canonical
/// "row already exists" signal a store maps to its own conflict error.
pub fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db) if db.is_unique_violation())
}

/// SQLite-backed persistence handle for Proxenos.
///
/// Owns the connection pool, the state directory path, and the exclusive
/// lock that guarantees only one daemon can operate on a given state
/// directory at a time.
pub struct Store {
    pool: SqlitePool,
    state_dir: PathBuf,
    _lock: StateLock,
    /// Held for the store's life when it was opened by
    /// [`open_prepared`](Self::open_prepared) (daemon startup), so the
    /// exclusion has no gap at store open; `None` from [`open`](Self::open).
    _early: Option<EarlyLock>,
}

impl Store {
    /// Open or create a store rooted at `state_dir`.
    ///
    /// Creates the directory if needed and tightens it to mode `0o700` on
    /// Unix. On Windows (gortyn/phase-8 review W44) a directory it creates is
    /// owned by the daemon's account with a protected DACL granting exactly
    /// that account and SYSTEM, inherited by everything beneath it; an EMPTY
    /// existing directory only that account and the OS could have touched is
    /// given the same; any other existing directory must already be so (its
    /// two entries inherited by files and subfolders), and `state.db`, its
    /// `-wal` / `-shm` / `-journal`, `config.toml` and `join.toml`, where
    /// present, must grant exactly those two, or the open refuses with
    /// [`StoreError::Custody`] naming the entry it found (the operator's
    /// threshold, 2026-10-16: `BUILTIN\Administrators` refuses too). A second
    /// proxd adopting the same empty directory at the same moment gets
    /// [`StoreError::AlreadyLocked`].
    /// Acquires the lockfile before touching the database, so the
    /// second concurrent opener fails fast with
    /// [`StoreError::AlreadyLocked`]. Opens `<state_dir>/state.db` with
    /// WAL journal mode, `synchronous = NORMAL`, foreign-key enforcement,
    /// and tightens the DB file to `0o600` on Unix. Applies all embedded
    /// migrations.
    ///
    /// A migration's checksum is computed over its SQL with every carriage
    /// return dropped, so it never depends on the checkout's line endings
    /// (what sqlx's `ignored-chars = ["\r"]` does, built here). Before the
    /// migrations run, a recorded checksum that a CRLF checkout's raw hash
    /// produced (any Windows bundle built before this) is healed to that value,
    /// with one WARN naming the versions. The heal is all or nothing, and an
    /// open sqlx would refuse anyway (a checksum that differs in another way,
    /// an applied version this build does not embed, a failed migration)
    /// writes nothing and is refused as before. A healed store keeps CRLF in
    /// its stored schema text (`sqlite_master.sql`).
    pub async fn open(state_dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let state_dir = state_dir.as_ref().to_path_buf();
        prepare_state_dir_unguarded(&state_dir)?.log(&state_dir);
        Self::open_after_preparation(state_dir, None).await
    }

    /// [`open`](Self::open) for daemon startup, under the [`EarlyLock`]
    /// startup took before its first read: exactly [`open`](Self::open)'s
    /// steps (the state directory's preparation, `daemon.lock`, the database,
    /// the migrations), and the store then holds `early` for its life beside
    /// `daemon.lock`, so the exclusion has no gap at store open
    /// (rr-join-j2-startorder-1: the preparation stays here, at the store
    /// open, as before the early lock).
    pub async fn open_prepared(early: EarlyLock) -> Result<Self, StoreError> {
        let state_dir = early.state_dir().to_path_buf();
        prepare_state_dir(&early)?.log(&state_dir);
        Self::open_after_preparation(state_dir, Some(early)).await
    }

    async fn open_after_preparation(
        state_dir: PathBuf,
        early: Option<EarlyLock>,
    ) -> Result<Self, StoreError> {
        let lock = StateLock::acquire(&state_dir)?;

        let db_path = state_dir.join("state.db");
        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .after_release(|conn, _| Box::pin(leaves_no_transaction(conn)))
            .connect_with(opts)
            .await?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600))?;
        }

        let migrations = checksummed_without_cr(sqlx::migrate!("./migrations").iter());
        let healed = heal_crlf_checksums(&pool, &migrations).await?;
        if !healed.is_empty() {
            tracing::warn!(
                versions = ?healed,
                "healed migration checksums that a CRLF checkout recorded (a Windows bundle \
                 built before line-ending-independent checksums); the SQL is identical, and \
                 every such bundle now refuses this store"
            );
        }
        let migrator = Migrator::new(Resolved(migrations)).await?;
        migrator.run(&pool).await?;

        Ok(Self {
            pool,
            state_dir,
            _lock: lock,
            _early: early,
        })
    }

    /// Access the underlying connection pool.
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Path to the state directory this store was opened against.
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// Drain in-flight queries and close the underlying pool, then
    /// release the state-directory lockfile when `self` drops.
    ///
    /// Use this on graceful daemon shutdown so the WAL is flushed and
    /// the next process to call [`Store::open`] on the same directory
    /// is guaranteed to see no in-flight writes.
    pub async fn close(self) {
        self.pool.close().await;
        // `self._lock` (the StateLock) drops here, releasing flock(2).
    }
}

/// Whether a connection given back to the pool may stay in it: not while sqlx
/// counts it as inside a transaction. One really open keeps the write lock and
/// fails every other connection's writes until this one is closed: without this
/// check, when sqlx retires the connection or proxd restarts.
///
/// How one stays open: its `Transaction` is never dropped, so no rollback is
/// queued, or the rollback fails. Before sqlx 0.9 a `begin_with` dropped at the
/// wrong moment did it too. sqlx counts the depth before it acknowledges a
/// BEGIN, so the first read here always sees it. An ordinary dropped
/// `Transaction` can still read as open, because its rollback is only queued;
/// the ping waits for that to run.
///
/// When SQLite itself rolls back on an error (a full disk), the count stays
/// until sqlx next handles a BEGIN, COMMIT or ROLLBACK there: since 0.9 it then
/// sees that no transaction is open and sets the count to zero. So a dropped
/// `Transaction` costs no connection there either. A BEGIN run as a plain query
/// is never counted, so this does not see it.
async fn leaves_no_transaction(conn: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    if !conn.is_in_transaction() {
        return Ok(true);
    }
    conn.ping().await?;
    if !conn.is_in_transaction() {
        return Ok(true);
    }
    tracing::warn!(
        "a database connection came back to the pool counted as inside a transaction; closing \
         it, which rolls back any transaction still open"
    );
    Ok(false)
}

/// A trusted file's read, or `None` when the file is gone: only if it is one
/// that `may_go`, the read failed with Windows' "file not found" (code 2), and
/// a second look at the name says code 2 as well. In every other case the
/// read's own error stands. Not every [`std::io::ErrorKind::NotFound`]: that is
/// also a path, a drive or a share that was not found, which does not say that
/// the file is gone. Outside [`windows_custody`], its one user, so that its
/// table runs on every lane.
#[cfg(any(windows, test))]
fn unless_gone<T, L>(
    read: std::io::Result<T>,
    may_go: bool,
    look_again: impl FnOnce() -> std::io::Result<L>,
) -> std::io::Result<Option<T>> {
    let not_found = |e: &std::io::Error| e.raw_os_error() == Some(2);
    match read {
        Ok(read) => Ok(Some(read)),
        Err(e) => {
            let gone =
                may_go && not_found(&e) && look_again().is_err_and(|again| not_found(&again));
            if gone { Ok(None) } else { Err(e) }
        }
    }
}

/// The Windows state directory's custody (gortyn/phase-8 review W44): the
/// glue between `Store::open` and `proxenos-ipc`'s ACL read/create/adopt. The
/// rule itself is `proxenos_ipc::state_custody`, platform-neutral and
/// table-tested on every lane.
#[cfg(windows)]
mod windows_custody {
    use super::StoreError;
    use proxenos_ipc::{StateObject, state_custody, state_dir_adoptable};
    use std::path::Path;

    /// The files in the state directory the daemon trusts on open, checked
    /// like `state.db` when present (review #667 #5): the store, SQLite's
    /// files beside it (a `-wal` or `-journal` left by a crash is replayed
    /// into the store on open; `-shm` indexes the `-wal`), and the launch
    /// defaults, the person's and the join's. Not every child: the directory
    /// also holds sandbox state, whose own custody is not this check's.
    pub(super) const CHECKED_FILES: [&str; 6] = [
        "state.db",
        "state.db-wal",
        "state.db-shm",
        "state.db-journal",
        "config.toml",
        "join.toml",
    ];

    /// The two of [`CHECKED_FILES`] that SQLite removes when the last
    /// connection to the store closes, so that a start beside a closing store
    /// can see one and then not find it.
    const REMOVED_ON_CLOSE: [&str; 2] = ["state.db-wal", "state.db-shm"];

    /// Create `state_dir` in custody, adopt an empty untouched one, or check
    /// an existing one; then check each of [`CHECKED_FILES`] that exists. The
    /// files are checked as well as the directory because a child's own DACL
    /// is what Windows enforces (every account holds the bypass-traverse
    /// privilege): a file left loose by an earlier ACL keeps its entries
    /// whatever the directory says now. Files created later inherit from the
    /// directory once it is in custody; a hand migration covers the ones that
    /// predate it.
    /// `Ok(true)` when it took an empty directory into custody (the caller
    /// logs it: [`super::Preparation`]).
    pub(super) fn prepare_state_dir(state_dir: &Path) -> Result<bool, StoreError> {
        let account = proxenos_ipc::current_process_user_sid()?;
        let refused = |path: &Path, found: String| StoreError::Custody {
            path: path.to_path_buf(),
            found,
            account: account.clone(),
        };
        match std::fs::symlink_metadata(state_dir) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(parent) = state_dir.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent)?;
                }
                match proxenos_ipc::create_owner_only_dir(state_dir, &account) {
                    // A concurrent creator won the race: the directory is
                    // judged below like any existing one.
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    other => other?,
                }
            }
            Err(e) => return Err(e.into()),
        }

        let mut took_custody = false;
        let read = proxenos_ipc::read_object_security(state_dir)?;
        if let Err(violation) = state_custody(read.security(), &account, StateObject::Directory) {
            let empty = is_empty(state_dir)?;
            if !state_dir_adoptable(read.security(), &account, empty) {
                let refusal = refused(state_dir, read.describe(&violation));
                // Review #667 #10: a directory that only its entries kept from
                // adoption may have been adopted, and populated, by a second
                // proxd starting on it at the same moment.
                return Err(if state_dir_adoptable(read.security(), &account, true) {
                    locked_or(state_dir, refusal)
                } else {
                    refusal
                });
            }
            drop(read);
            proxenos_ipc::adopt_owner_only_dir(state_dir, &account)?;
            let adopted = proxenos_ipc::read_object_security(state_dir)?;
            state_custody(adopted.security(), &account, StateObject::Directory)
                .map_err(|violation| refused(state_dir, adopted.describe(&violation)))?;
            #[cfg(test)]
            rig::after_adoption(state_dir);
            // Nothing may have arrived between the emptiness check and the
            // DACL change: only the account and the OS could write it, but a
            // child created in that gap would not be vouched for — unless it
            // is a second proxd's lock, held: that proxd adopted the same
            // empty directory at the same moment (review #667 #10).
            if !is_empty(state_dir)? {
                return Err(locked_or(
                    state_dir,
                    refused(
                        state_dir,
                        "it gained an entry while it was being taken into custody".to_string(),
                    ),
                ));
            }
            took_custody = true;
        }

        for name in CHECKED_FILES {
            let file = state_dir.join(name);
            match std::fs::symlink_metadata(&file) {
                Ok(_) => {}
                // Only an absent file has nothing to vouch for. Any other
                // failure refuses rather than skip a file that may be there
                // (Astra review A8-01).
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            }
            #[cfg(test)]
            rig::after_look(name, &file);
            let may_go = REMOVED_ON_CLOSE.contains(&name);
            let read = proxenos_ipc::read_object_security(&file);
            let look_again = || std::fs::symlink_metadata(&file);
            let Some(read) = super::unless_gone(read, may_go, look_again)? else {
                continue;
            };
            state_custody(read.security(), &account, StateObject::File)
                .map_err(|violation| refused(&file, read.describe(&violation)))?;
        }
        Ok(took_custody)
    }

    /// [`StoreError::AlreadyLocked`] when another process holds
    /// `state_dir`'s lock file; `refusal` otherwise (no lock file, one no one
    /// holds, or a look that fails any other way), except that a link at the
    /// lock's name is its own refusal, as `lock_exclusive` gives it. Never
    /// loosens: every answer refuses the open.
    fn locked_or(state_dir: &Path, refusal: StoreError) -> StoreError {
        match super::StateLock::is_held(state_dir) {
            Ok(true) => StoreError::AlreadyLocked,
            Err(link @ StoreError::LockIsALink { .. }) => link,
            Ok(false) | Err(_) => refusal,
        }
    }

    fn is_empty(dir: &Path) -> Result<bool, StoreError> {
        Ok(std::fs::read_dir(dir)?.next().is_none())
    }

    /// Two windows another process can race through, opened on demand by a
    /// rig; whatever is armed runs once, on this thread. One is right after
    /// the open adopts a directory and before it re-checks emptiness (review
    /// #667 #10). The other is between the look at a trusted file and the read
    /// of its security (owed release-readiness/t9/170).
    #[cfg(test)]
    pub(super) mod rig {
        use std::cell::RefCell;
        use std::path::Path;

        type Hook = Box<dyn FnOnce(&Path)>;

        thread_local! {
            static AFTER_ADOPTION: RefCell<Option<Hook>> = const { RefCell::new(None) };
            static AFTER_LOOK: RefCell<Option<(&'static str, Hook)>> =
                const { RefCell::new(None) };
        }

        /// Run `hook` once, after the next adoption on this thread.
        pub(crate) fn arm(hook: impl FnOnce(&Path) + 'static) {
            AFTER_ADOPTION.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
        }

        pub(crate) fn after_adoption(state_dir: &Path) {
            if let Some(hook) = AFTER_ADOPTION.with(|slot| slot.borrow_mut().take()) {
                hook(state_dir);
            }
        }

        /// Run `hook` once with the path of the trusted file `name`, when the
        /// walk on this thread has seen that it is there.
        pub(crate) fn arm_after_look(name: &'static str, hook: impl FnOnce(&Path) + 'static) {
            AFTER_LOOK.with(|slot| *slot.borrow_mut() = Some((name, Box::new(hook))));
        }

        pub(crate) fn after_look(name: &str, file: &Path) {
            let hook = AFTER_LOOK.with(|slot| {
                slot.borrow_mut()
                    .take_if(|(armed, _)| *armed == name)
                    .map(|(_, hook)| hook)
            });
            if let Some(hook) = hook {
                hook(file);
            }
        }
    }
}

/// The embedded migrations, each with its checksum recomputed over its SQL with
/// every `\r` dropped; the SQL that runs is unchanged.
///
/// sqlx checksums the embedded bytes unless told to leave some out, so a CRLF
/// checkout (an autocrlf Windows clone) and an LF one stamp different checksums
/// for the same SQL and refuse each other's stores. This is the semantics of
/// sqlx's `[migrate] ignored-chars = ["\r"]`, so adopting that changes no
/// recorded checksum. For LF SQL, every store this repo has ever stamped
/// outside a CRLF checkout, the value is unchanged. The digest is sqlx's own
/// `Migration::new`, so it cannot drift from the algorithm sqlx compares.
fn checksummed_without_cr<'m>(embedded: impl IntoIterator<Item = &'m Migration>) -> Vec<Migration> {
    embedded
        .into_iter()
        .map(|m| Migration {
            checksum: Migration::new(
                m.version,
                m.description.clone(),
                m.migration_type,
                AssertSqlSafe(m.sql.as_str().replace('\r', "")).into_sql_str(),
                m.no_tx,
            )
            .checksum,
            ..m.clone()
        })
        .collect()
}

/// A resolved migration list, handed to [`Migrator::new`] (sqlx's public way to
/// build a migrator from migrations it did not read itself).
#[derive(Debug)]
struct Resolved(Vec<Migration>);

impl<'s> MigrationSource<'s> for Resolved {
    fn resolve(
        self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Migration>, sqlx::error::BoxDynError>> + Send + 's>>
    {
        Box::pin(async move { Ok(self.0) })
    }
}

/// Heal every recorded checksum that is the raw hash a CRLF checkout of that
/// migration produced, to the line-ending-independent checksum; return the
/// versions healed.
///
/// Until the checksum dropped carriage returns, the hosted Windows runner
/// (autocrlf) embedded CRLF SQL, so every Windows bundle built before this
/// change (releases through 0.29.0, pre-merge and branch bundles) stamped
/// `Sha384` of the CRLF bytes. No build of this code stamps that form, so the
/// heal runs once per store such a build created. Equality with the CRLF form
/// of this build's exact SQL is the whole proof; no version bound is needed.
///
/// All or nothing, and a store the recorded rows already condemn is never
/// written: a recorded checksum that is neither value, an applied version this
/// build does not embed (a newer build's store), or a migration sqlx recorded
/// as failed means
/// nothing is written, and `run` refuses the store exactly as it would have. A
/// pending migration that then fails to apply leaves the heal committed. The
/// transaction is deferred, so an open with nothing to heal takes no write
/// lock.
async fn heal_crlf_checksums(
    pool: &SqlitePool,
    migrations: &[Migration],
) -> Result<Vec<i64>, StoreError> {
    let mut tx = pool.begin().await?;
    // `run` creates the table; a fresh database has nothing to heal.
    let has_table: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(&mut *tx)
    .await?;
    if has_table.is_none() {
        return Ok(Vec::new());
    }

    let recorded: Vec<(i64, Vec<u8>, bool)> =
        sqlx::query_as("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *tx)
            .await?;
    let by_version: HashMap<i64, &Migration> = migrations
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .map(|m| (m.version, m))
        .collect();

    let mut to_heal = Vec::new();
    for (version, stored, success) in &recorded {
        let Some(m) = by_version.get(version) else {
            return Ok(Vec::new());
        };
        if !success {
            return Ok(Vec::new());
        }
        if stored.as_slice() == &*m.checksum {
            continue;
        }
        if stored.as_slice() != crlf_checksum(m).as_slice() {
            return Ok(Vec::new());
        }
        to_heal.push(*m);
    }
    if to_heal.is_empty() {
        return Ok(Vec::new());
    }

    for m in &to_heal {
        sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = ?")
            .bind(&*m.checksum)
            .bind(m.version)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(to_heal.iter().map(|m| m.version).collect())
}

/// The checksum sqlx stamped for `m` from a CRLF checkout: `Sha384` of its
/// SQL with every line ending CRLF. The migrations hold no bare CR (they are LF
/// in the index under `*.sql text eol=lf`), so this is exactly the autocrlf
/// smudge of the committed bytes, whichever form this build embedded.
fn crlf_checksum(m: &Migration) -> Vec<u8> {
    let crlf = m.sql.as_str().replace('\r', "").replace('\n', "\r\n");
    Migration::new(
        m.version,
        m.description.clone(),
        m.migration_type,
        AssertSqlSafe(crlf).into_sql_str(),
        m.no_tx,
    )
    .checksum
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owed release-readiness/t9/140: both commands the refusal prints quote
    /// `<dir>`, which the reader replaces with a folder whose path can hold a
    /// space. Each grant is quoted too: PowerShell runs a bare `(OI)` as a
    /// command.
    #[test]
    fn the_custody_refusal_prints_commands_that_paste_whole() {
        let text = StoreError::Custody {
            path: PathBuf::from(r"D:\proxenos"),
            found: "its DACL grants BUILTIN\\Administrators (S-1-5-32-544)".to_string(),
            account: "S-1-5-21-1-2-3-1001".to_string(),
        }
        .to_string();
        for command in [
            r#"(icacls "<dir>" /setowner *S-1-5-21-1-2-3-1001, then"#,
            r#"then icacls "<dir>" /inheritance:r /grant:r "*S-1-5-21-1-2-3-1001:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F")"#,
        ] {
            assert!(text.contains(command), "missing {command}: {text}");
        }
    }

    #[test]
    fn rfc3339_round_trips_with_z_suffix() {
        let s = now_rfc3339().expect("now formats");
        assert!(s.ends_with('Z'), "expected RFC 3339 Z suffix, got {s}");
        let parsed = parse_rfc3339(&s).expect("parses back");
        assert_eq!(format_rfc3339(parsed).expect("re-formats"), s);
    }

    #[tokio::test]
    async fn open_applies_migrations_and_seeds_roles() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roles")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(count, 4);

        let owner_name: String = sqlx::query_scalar("SELECT name FROM roles WHERE id = 'owner'")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(owner_name, "Owner");
    }

    #[tokio::test]
    async fn close_releases_lock_so_reopen_succeeds() {
        let tmp = tempfile::TempDir::new().unwrap();
        let first = Store::open(tmp.path()).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roles")
            .fetch_one(first.pool())
            .await
            .unwrap();
        assert_eq!(count, 4);
        first.close().await;

        // Second open against the same dir must succeed: the prior
        // close drained the pool and dropped the StateLock.
        let _second = Store::open(tmp.path()).await.unwrap();
    }

    #[tokio::test]
    async fn second_open_errors_already_locked() {
        let tmp = tempfile::TempDir::new().unwrap();
        let _first = Store::open(tmp.path()).await.unwrap();
        match Store::open(tmp.path()).await {
            Err(StoreError::AlreadyLocked) => {}
            Err(other) => panic!("expected AlreadyLocked, got error: {other:?}"),
            Ok(_) => panic!("expected AlreadyLocked, got Ok"),
        }
    }

    /// Add one macOS extended entry with `chmod +a`; only its exit status
    /// is read.
    #[cfg(target_os = "macos")]
    fn add_acl_entry(path: &Path, entry: &str) {
        let status = std::process::Command::new("/bin/chmod")
            .arg("+a")
            .arg(entry)
            .arg(path)
            .status()
            .expect("run /bin/chmod");
        assert!(status.success(), "chmod +a {entry:?} {}", path.display());
    }

    // owed release-readiness/t9/110: a state directory whose mode is 0700
    // but which carries an allow entry is refused before anything is
    // created in it, and the refusal names the fix.
    // The fix is quoted: the default macOS state directory sits under
    // "Application Support", so a pasted unquoted path splits and fails.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_state_dir_with_an_extended_allow_entry_is_refused() {
        for name in ["state", "state dir"] {
            let tmp = tempfile::TempDir::new().unwrap();
            let state_dir = tmp.path().join(name);
            std::fs::create_dir(&state_dir).unwrap();
            add_acl_entry(&state_dir, "nobody allow list,file_inherit");
            let held = EarlyLock::acquire(&state_dir).unwrap();
            let err = prepare_state_dir(&held).unwrap_err();
            assert!(
                matches!(err, StoreError::ExtendedAllowEntry { .. }),
                "{name}: {err:?}"
            );
            let text = err.to_string();
            assert!(
                text.contains(&format!("chmod -R -N '{}'", state_dir.display())),
                "{name}: the refusal names the fix: {text}"
            );
            assert_eq!(std::fs::read_dir(&state_dir).unwrap().count(), 0);
        }
    }

    // A deny-only entry passes: macOS puts `everyone deny delete` on home
    // folders, and deny entries only narrow access.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_state_dir_with_only_a_deny_entry_is_prepared() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        std::fs::create_dir(&state_dir).unwrap();
        add_acl_entry(&state_dir, "everyone deny delete");
        let held = EarlyLock::acquire(&state_dir).unwrap();
        prepare_state_dir(&held).unwrap().log(&state_dir);
    }

    /// The early lock refuses a second taker BEFORE anything is created: over
    /// an absent state directory the busy attempt leaves the directory absent
    /// and the parent holding only the lock file the holder made.
    #[test]
    fn a_held_early_lock_refuses_a_second_taker_and_creates_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        let held = EarlyLock::acquire(&state_dir).unwrap();
        assert!(
            !state_dir.exists(),
            "taking the lock never creates the state dir"
        );
        let lock_path = held.path().to_path_buf();
        assert_eq!(lock_path.file_name().unwrap(), ".state.proxd-lock");
        assert_eq!(
            lock_path.parent().unwrap(),
            std::fs::canonicalize(tmp.path()).unwrap(),
            "beside the state dir, in its canonical parent"
        );

        assert!(matches!(
            EarlyLock::acquire(&state_dir),
            Err(StoreError::AlreadyLocked)
        ));
        assert!(!state_dir.exists(), "a busy attempt creates nothing");
        let entries: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from(".state.proxd-lock")]);

        drop(held);
        let again = EarlyLock::acquire(&state_dir).unwrap();
        assert_eq!(
            again.path(),
            lock_path,
            "the lock file is reused, never deleted"
        );
    }

    /// A lock file's name holding a symbolic link is refused, and the link's
    /// target is never created: for `daemon.lock` and for the early lock.
    #[cfg(unix)]
    #[test]
    fn a_lock_file_that_is_a_link_is_refused_and_its_target_never_made() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        std::fs::create_dir(&state_dir).unwrap();
        let target = tmp.path().join("made-through-the-link");
        std::os::unix::fs::symlink(&target, state_dir.join("daemon.lock")).unwrap();
        let got = StateLock::acquire(&state_dir);
        assert!(!target.exists(), "daemon.lock's link target was created");
        assert!(
            matches!(got, Err(StoreError::LockIsALink { .. })),
            "{:?}",
            got.as_ref().err().map(ToString::to_string)
        );

        let early = early_lock_path(&state_dir).unwrap();
        std::os::unix::fs::symlink(&target, &early).unwrap();
        let got = EarlyLock::acquire(&state_dir);
        assert!(!target.exists(), "the early lock's link target was created");
        assert!(
            matches!(got, Err(StoreError::LockIsALink { .. })),
            "{:?}",
            got.as_ref().err().map(ToString::to_string)
        );
    }

    /// The Windows half: a link at the lock's name is judged before the open
    /// and refused, its target never created. Making a symbolic link on
    /// Windows needs the privilege (or Developer Mode). On CI (`CI` set) a
    /// runner without it FAILS, so a green Windows lane means this ran; a
    /// developer's machine without it says so and checks nothing.
    #[cfg(windows)]
    #[test]
    fn a_lock_file_that_is_a_link_is_refused_on_windows() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        std::fs::create_dir(&state_dir).unwrap();
        let target = tmp.path().join("made-through-the-link");
        if let Err(e) = std::os::windows::fs::symlink_file(&target, state_dir.join("daemon.lock")) {
            if std::env::var_os("CI").is_some() {
                panic!("CI cannot make a symbolic link here ({e}), so this pin checks nothing");
            }
            eprintln!("SKIPPED: this runner cannot make a symbolic link ({e})");
            return;
        }
        let got = StateLock::acquire(&state_dir);
        assert!(!target.exists(), "daemon.lock's link target was created");
        assert!(
            matches!(got, Err(StoreError::LockIsALink { .. })),
            "{:?}",
            got.as_ref().err().map(ToString::to_string)
        );
    }

    /// Two spellings of one existing directory take ONE lock: a symlink to it
    /// and a relative path through `..` both resolve to the canonical
    /// directory before the lock is placed.
    #[cfg(unix)]
    #[test]
    fn two_spellings_of_one_state_dir_take_one_early_lock() {
        let tmp = tempfile::TempDir::new().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let held = EarlyLock::acquire(&real).unwrap();
        assert!(matches!(
            EarlyLock::acquire(&link),
            Err(StoreError::AlreadyLocked)
        ));
        let dotted = real.join("..").join("real");
        assert!(matches!(
            EarlyLock::acquire(&dotted),
            Err(StoreError::AlreadyLocked)
        ));
        assert!(!tmp.path().join(".link.proxd-lock").exists());
        drop(held);
    }

    /// Daemon startup's path: the store opened under the early lock holds it
    /// for its life (no gap at store open), and its close releases it.
    #[tokio::test]
    async fn open_prepared_holds_the_early_lock_until_close() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        let early = EarlyLock::acquire(&state_dir).unwrap();
        assert!(!state_dir.exists(), "the lock alone creates no state dir");
        let store = Store::open_prepared(early).await.unwrap();
        assert!(state_dir.is_dir(), "the store open prepares the state dir");

        assert!(matches!(
            EarlyLock::acquire(&state_dir),
            Err(StoreError::AlreadyLocked)
        ));
        assert!(matches!(
            StateLock::acquire(&state_dir),
            Err(StoreError::AlreadyLocked)
        ));
        store.close().await;
        let _early = EarlyLock::acquire(&state_dir).unwrap();
        let _state = StateLock::acquire(&state_dir).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn state_dir_and_db_have_tight_perms() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let dir_mode = std::fs::metadata(store.state_dir())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        let db_mode = std::fs::metadata(store.state_dir().join("state.db"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(db_mode, 0o600);
    }

    /// Astra review A8-01, on every lane (the glue is Windows-only, its
    /// source is not): the trusted-file walk skips a file only when the look
    /// at it says it is absent, or when `unless_gone` finds that it went away
    /// after that; any other failure refuses the open. This test holds the look.
    /// `only_a_file_that_may_go_and_is_gone_is_skipped_table` holds the function
    /// the read goes through, not that the walk calls it. The scrape reads code
    /// only, so a commented-out arm cannot satisfy it.
    #[test]
    fn the_trusted_file_walk_skips_only_an_absent_file() {
        let code: String = include_str!("lib.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let anchor = concat!("for name in ", "CHECKED_FILES {\n");
        assert_eq!(code.matches(anchor).count(), 1, "one trusted-file walk");
        let body = code
            .split_once(anchor)
            .expect("the walk")
            .1
            .split_once("\n        }\n")
            .expect("the walk is unclosed")
            .0;
        for arm in [
            concat!("match std::fs::", "symlink_metadata(&file) {"),
            "Ok(_) => {}",
            concat!(
                "Err(e) if e.kind() == std::io::ErrorKind::",
                "NotFound => continue,"
            ),
            "Err(e) => return Err(e.into()),",
        ] {
            assert!(body.contains(arm), "missing `{arm}`: {body}");
        }
        assert!(!body.contains(".is_ok()"), "{body}");
        assert_eq!(body.matches("=>").count(), 3, "exactly three arms: {body}");
    }

    /// Owed release-readiness/t9/170: a file is skipped only when it may go,
    /// the read says code 2 ("file not found") and the second look says code 2
    /// too. Otherwise the read's own error stands: for another file, for path
    /// not found (3), access denied (5), a drive (15) or a share (53, 67) not
    /// found, a path of 260 characters or more (123, measured), for a "not
    /// found" without a code, and when the second look finds the name or fails
    /// in another way. The second look runs only when it can decide.
    #[test]
    fn only_a_file_that_may_go_and_is_gone_is_skipped_table() {
        use std::io::{Error, ErrorKind, Result};
        let code = |code: i32| Error::from_raw_os_error(code);
        let unused = || -> Result<()> { panic!("no second look here") };
        let read = unless_gone(Ok(7), true, unused).unwrap();
        assert_eq!(read, Some(7));
        let skipped = unless_gone::<u8, ()>(Err(code(2)), true, || Err(code(2)));
        assert_eq!(skipped.unwrap(), None);

        let kept = unless_gone::<u8, ()>(Err(code(2)), false, unused);
        assert_eq!(kept.unwrap_err().raw_os_error(), Some(2));
        for other in [3, 5, 15, 53, 67, 123] {
            let kept = unless_gone::<u8, ()>(Err(code(other)), true, unused);
            assert_eq!(kept.unwrap_err().raw_os_error(), Some(other));
        }
        let kept = unless_gone::<u8, ()>(Err(ErrorKind::NotFound.into()), true, unused);
        assert_eq!(kept.unwrap_err().raw_os_error(), None);

        let kept = unless_gone::<u8, ()>(Err(code(2)), true, || Ok(()));
        assert_eq!(kept.unwrap_err().raw_os_error(), Some(2));
        for again in [3, 5] {
            let kept = unless_gone::<u8, ()>(Err(code(2)), true, || Err(code(again)));
            assert_eq!(kept.unwrap_err().raw_os_error(), Some(2));
        }
    }

    /// W44's Windows pins. `icacls` adds the extra entry: its `*SID` input is
    /// locale-independent and its output is not read.
    #[cfg(windows)]
    fn grant_everyone(path: &std::path::Path, inherit: bool) {
        let grant = if inherit {
            "*S-1-1-0:(OI)(CI)(R)"
        } else {
            "*S-1-1-0:(R)"
        };
        let status = std::process::Command::new("icacls")
            .arg(path)
            .args(["/grant", grant])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant {grant}");
    }

    /// The custody the open must leave (or find) on `path`.
    #[cfg(windows)]
    fn custody(path: &std::path::Path, object: proxenos_ipc::StateObject) {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        let read = proxenos_ipc::read_object_security(path).unwrap();
        assert_eq!(
            proxenos_ipc::state_custody(read.security(), &account, object),
            Ok(()),
            "{}: {:?}",
            path.display(),
            read.security()
        );
    }

    /// Run `icacls` with `args` (`*SID` inputs: locale-independent; output
    /// not read).
    #[cfg(windows)]
    fn icacls(path: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("icacls")
            .arg(path)
            .args(args)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls {args:?}");
    }

    /// The open refuses `path` for custody, naming Everyone by `NAME (SID)`.
    #[cfg(windows)]
    fn refused_naming_everyone(opened: Result<Store, StoreError>, path: &std::path::Path) {
        match opened {
            Err(StoreError::Custody {
                path: refused,
                found,
                ..
            }) => {
                assert_eq!(refused, path);
                // Everyone always resolves (review #667 #14: the name is
                // rendered on this path only); the name is locale-dependent.
                assert!(
                    found.starts_with("its DACL grants ") && found.ends_with(" (S-1-1-0)"),
                    "{found}"
                );
            }
            Err(other) => panic!("expected a custody refusal, got {other}"),
            Ok(_) => panic!("expected a custody refusal, got an open store"),
        }
    }

    /// A state directory the open CREATES is owned by this account and
    /// grants exactly it and SYSTEM, and `state.db` inherits that.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_created_state_dir_is_in_custody() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("nested").join("state");
        let store = Store::open(&dir).await.unwrap();
        custody(&dir, proxenos_ipc::StateObject::Directory);
        custody(&dir.join("state.db"), proxenos_ipc::StateObject::File);
        store.close().await;
        // And a reopen finds it in custody, unchanged.
        Store::open(&dir).await.unwrap().close().await;
    }

    /// An EMPTY existing directory only this account and the OS could have
    /// touched (a fresh temporary directory) is taken into custody.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_empty_existing_dir_is_taken_into_custody() {
        let tmp = tempfile::TempDir::new().unwrap();
        Store::open(tmp.path()).await.unwrap().close().await;
        custody(tmp.path(), proxenos_ipc::StateObject::Directory);
    }

    /// An existing state directory granting one more principal refuses,
    /// naming it — and creates nothing in it.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_existing_state_dir_granting_another_principal_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        Store::open(&dir).await.unwrap().close().await;
        grant_everyone(&dir, true);
        match Store::open(&dir).await {
            Err(StoreError::Custody { path, found, .. }) => {
                assert_eq!(path, dir);
                assert!(found.contains("S-1-1-0"), "{found}");
            }
            Err(other) => panic!("expected a custody refusal, got {other}"),
            Ok(_) => panic!("expected a custody refusal, got an open store"),
        }
        // An EMPTY such directory refuses too: Everyone is never adopted.
        let empty = tmp.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        grant_everyone(&empty, true);
        assert!(matches!(
            Store::open(&empty).await,
            Err(StoreError::Custody { .. })
        ));
        assert!(
            std::fs::read_dir(&empty).unwrap().next().is_none(),
            "a refused directory gets no lock file and no database"
        );
    }

    /// A POPULATED existing directory is never adopted, whatever it grants:
    /// a file in it was written before custody, so it refuses unless the
    /// directory is already owner + SYSTEM only.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_populated_dir_out_of_custody_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        grant_everyone(&dir, true);
        std::fs::write(dir.join("config.toml"), b"").unwrap();
        assert!(matches!(
            Store::open(&dir).await,
            Err(StoreError::Custody { .. })
        ));
    }

    /// A `state.db` that grants another principal refuses, named, even under
    /// a directory in custody.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_state_db_granting_another_principal_is_refused() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        Store::open(&dir).await.unwrap().close().await;
        grant_everyone(&dir.join("state.db"), false);
        refused_naming_everyone(Store::open(&dir).await, &dir.join("state.db"));
    }

    /// Review #667 #5: each file beside `state.db` that the daemon trusts on
    /// open — SQLite's `-wal`, `-shm` and `-journal` (replayed into the store)
    /// and the launch defaults, `config.toml` and `join.toml` — refuses the same
    /// way when it grants another principal, even under a directory in custody. A row per
    /// file, each in a fresh directory; the refusal comes before SQLite reads
    /// any of them, so their bytes are irrelevant. No store is opened before
    /// the refusal: a closed store can still hold `state.db-shm` mapped for a
    /// moment, and writing a mapped file fails (`ERROR_USER_MAPPED_FILE`), and
    /// closing the last connection in WAL mode deletes `-wal` and `-shm`, so a
    /// row's file would be gone before its grant (both seen on the Windows
    /// lane, 2026-10-16). The directory is created in custody by the
    /// production creator, and the inherited file is judged by the rule
    /// directly.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_trusted_file_beside_the_store_granting_another_principal_is_refused_table() {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        for name in [
            "state.db-wal",
            "state.db-shm",
            "state.db-journal",
            "config.toml",
            "join.toml",
        ] {
            let tmp = tempfile::TempDir::new().unwrap();
            let dir = tmp.path().join("state");
            proxenos_ipc::create_owner_only_dir(&dir, &account).unwrap();
            let file = dir.join(name);
            std::fs::write(&file, b"").unwrap();
            // Inherited from the directory in custody, it passes the rule.
            custody(&file, proxenos_ipc::StateObject::File);
            grant_everyone(&file, false);
            refused_naming_everyone(Store::open(&dir).await, &file);
        }
        // And the table is the glue's list, less the store's own row above.
        assert_eq!(
            windows_custody::CHECKED_FILES,
            [
                "state.db",
                "state.db-wal",
                "state.db-shm",
                "state.db-journal",
                "config.toml",
                "join.toml"
            ]
        );
    }

    /// Owed release-readiness/t9/170: a trusted file goes away between the look
    /// at it and the read of its security. `-wal` and `-shm`, which SQLite
    /// removes when another process closes the store, are absent then, and the
    /// open goes on. Any other one refuses the open, with the read's error.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_trusted_file_that_goes_away_during_the_check_table() {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        let mut wrong = Vec::new();
        for (name, opens) in [
            ("state.db", false),
            ("state.db-wal", true),
            ("state.db-shm", true),
            ("state.db-journal", false),
            ("config.toml", false),
            ("join.toml", false),
        ] {
            let tmp = tempfile::TempDir::new().unwrap();
            let dir = tmp.path().join("state");
            proxenos_ipc::create_owner_only_dir(&dir, &account).unwrap();
            std::fs::write(dir.join(name), b"").unwrap();
            let gone = std::rc::Rc::new(std::cell::Cell::new(false));
            let slot = gone.clone();
            windows_custody::rig::arm_after_look(name, move |file| {
                std::fs::remove_file(file).expect("INSTRUMENT: the file is removed");
                slot.set(true);
            });
            let opened = Store::open(&dir).await;
            assert!(gone.get(), "INSTRUMENT: {name}: the window was reached");
            match opened {
                Ok(store) => {
                    store.close().await;
                    if !opens {
                        wrong.push(format!("{name}: opened"));
                    }
                }
                Err(StoreError::Io(e)) if !opens && e.raw_os_error() == Some(2) => {}
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
        assert!(
            wrong.is_empty(),
            "a file that went away was judged wrongly: {wrong:#?}"
        );
    }

    /// Review #667 #4 and the coordinator's question (2026-10-16): a state
    /// directory migrated BY HAND the way the staged seat scripts do it —
    /// `/setowner` to the account, then `/inheritance:r /grant:r` the account
    /// and SYSTEM `(OI)(CI)F` — opens, and its children, which carry only the
    /// INHERITED owner and SYSTEM entries afterwards, pass. Before the
    /// migration (inheritance from above re-enabled) the same directory
    /// refuses.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_hand_migrated_dir_with_inherited_only_children_opens() {
        let account = proxenos_ipc::current_process_user_sid().unwrap();
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        Store::open(&dir).await.unwrap().close().await;
        std::fs::write(dir.join("config.toml"), b"").unwrap();
        // A zero-length journal is never hot: SQLite ignores it.
        std::fs::write(dir.join("state.db-journal"), b"").unwrap();
        // The pre-migration posture: inheriting from above (the profile's).
        icacls(&dir, &["/inheritance:e"]);
        assert!(
            matches!(Store::open(&dir).await, Err(StoreError::Custody { .. })),
            "INSTRUMENT: the un-migrated directory refuses"
        );
        // The staged migration, verbatim but for `*SID` names.
        icacls(&dir, &["/setowner", &format!("*{account}")]);
        icacls(
            &dir,
            &[
                "/inheritance:r",
                "/grant:r",
                &format!("*{account}:(OI)(CI)F"),
                "*S-1-5-18:(OI)(CI)F",
            ],
        );
        Store::open(&dir).await.unwrap().close().await;
        custody(&dir, proxenos_ipc::StateObject::Directory);
        for name in ["state.db", "config.toml", "state.db-journal"] {
            let file = dir.join(name);
            if !file.exists() {
                continue; // SQLite may have deleted the empty journal.
            }
            custody(&file, proxenos_ipc::StateObject::File);
            let read = proxenos_ipc::read_object_security(&file).unwrap();
            let entries = read.security().dacl.clone().unwrap();
            assert!(
                !entries.is_empty()
                    && entries.iter().all(|entry| matches!(
                        entry,
                        proxenos_ipc::DaclEntry::Allow { flags, .. } if flags & 0x10 != 0
                    )),
                "{name}: inherited entries only: {entries:?}"
            );
        }
    }

    /// Review #667 #10, the window after adoption: a second proxd that
    /// adopted the same empty directory at the same moment and now HOLDS its
    /// lock answers [`StoreError::AlreadyLocked`], not a custody refusal.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_second_opener_adopting_the_same_dir_is_already_locked() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        let held = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = held.clone();
        windows_custody::rig::arm(move |dir| {
            *slot.borrow_mut() = Some(StateLock::acquire(dir).expect("the other proxd's lock"));
        });
        match Store::open(&dir).await {
            Err(StoreError::AlreadyLocked) => {}
            Err(other) => panic!("expected AlreadyLocked, got {other}"),
            Ok(_) => panic!("expected AlreadyLocked, got an open store"),
        }
        assert!(
            held.borrow().is_some(),
            "INSTRUMENT: the window was reached"
        );
    }

    /// Review #667 #10 does not loosen: an entry that arrives in the same
    /// window and is NOT a held lock still refuses for custody.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_entry_arriving_during_adoption_still_refuses() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        windows_custody::rig::arm(|dir| std::fs::write(dir.join("daemon.lock"), b"").unwrap());
        match Store::open(&dir).await {
            Err(StoreError::Custody { found, .. }) => {
                assert!(found.contains("gained an entry"), "{found}")
            }
            Err(other) => panic!("expected a custody refusal, got {other}"),
            Ok(_) => panic!("expected a custody refusal, got an open store"),
        }
    }

    /// The last outside read's finding 8: on the custody-refusal path the
    /// startup probe refuses a `daemon.lock` that is a link when it looks, giving
    /// the link refusal. A state directory that would be adoptable if empty,
    /// holding only `daemon.lock` as a link to an absent file. On CI (`CI`
    /// set) a runner that cannot make a link FAILS, so a green Windows lane
    /// means this ran.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_startup_probe_never_opens_daemon_lock_through_a_link() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        let target = tmp.path().join("made-through-the-link");
        if let Err(e) = std::os::windows::fs::symlink_file(&target, dir.join("daemon.lock")) {
            if std::env::var_os("CI").is_some() {
                panic!("CI cannot make a symbolic link here ({e}), so this pin checks nothing");
            }
            eprintln!("SKIPPED: this runner cannot make a symbolic link ({e})");
            return;
        }
        match Store::open(&dir).await {
            Err(StoreError::LockIsALink { .. }) => {}
            Err(other) => panic!("expected the link refusal, got {other}"),
            Ok(_) => panic!("expected the link refusal, got an open store"),
        }
        assert!(!target.exists(), "the link's target was created");
    }

    /// The look at a state directory's lock: held, not held, or no answer. It
    /// creates nothing, and the lock can be taken right after it.
    #[cfg(windows)]
    #[test]
    fn a_look_at_the_state_lock_says_whether_it_is_held() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        assert!(!StateLock::is_held(&dir).unwrap(), "no directory");
        std::fs::create_dir(&dir).unwrap();
        assert!(!StateLock::is_held(&dir).unwrap(), "no lock file");
        assert!(
            std::fs::read_dir(&dir).unwrap().next().is_none(),
            "the look made a file"
        );

        let held = StateLock::acquire(&dir).unwrap();
        assert!(StateLock::is_held(&dir).unwrap(), "held");
        drop(held);
        assert!(!StateLock::is_held(&dir).unwrap(), "let go");
        drop(StateLock::acquire(&dir).expect("the look keeps nothing open"));

        std::fs::remove_file(dir.join("daemon.lock")).unwrap();
        std::fs::create_dir(dir.join("daemon.lock")).unwrap();
        assert!(
            matches!(StateLock::is_held(&dir), Err(StoreError::Io(_))),
            "what cannot be opened is no answer"
        );
    }

    /// Review #667 #10, the window before adoption: the second opener reads
    /// the directory before the first adopts it, then finds it populated by
    /// the first's held lock — AlreadyLocked, not the stale reading's custody
    /// refusal. The same directory with an UNHELD lock file still refuses.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_adoptable_dir_populated_only_by_a_held_lock_is_already_locked() {
        let tmp = tempfile::TempDir::new().unwrap();
        let dir = tmp.path().join("state");
        std::fs::create_dir(&dir).unwrap();
        let held = StateLock::acquire(&dir).unwrap();
        match Store::open(&dir).await {
            Err(StoreError::AlreadyLocked) => {}
            Err(other) => panic!("expected AlreadyLocked, got {other}"),
            Ok(_) => panic!("expected AlreadyLocked, got an open store"),
        }
        drop(held);
        assert!(
            matches!(Store::open(&dir).await, Err(StoreError::Custody { .. })),
            "a lock file no one holds is an entry like any other"
        );
    }

    #[tokio::test]
    async fn two_users_have_disjoint_role_bindings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();

        for (id, handle, display) in &[
            ("00000000-0000-4000-8000-000000000001", "alice", "Alice"),
            ("00000000-0000-4000-8000-000000000002", "bob", "Bob"),
        ] {
            sqlx::query(
                "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
                 VALUES (?, ?, ?, 'active', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
            )
            .bind(id)
            .bind(handle)
            .bind(display)
            .execute(store.pool())
            .await
            .unwrap();
        }

        sqlx::query(
            "INSERT INTO role_bindings (id, user_id, role_id, granted_at) \
             VALUES (?, ?, 'owner', '2024-01-01T00:00:00Z')",
        )
        .bind("00000000-0000-4000-8000-000000000011")
        .bind("00000000-0000-4000-8000-000000000001")
        .execute(store.pool())
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO role_bindings (id, user_id, role_id, granted_at) \
             VALUES (?, ?, 'operator', '2024-01-01T00:00:00Z')",
        )
        .bind("00000000-0000-4000-8000-000000000012")
        .bind("00000000-0000-4000-8000-000000000002")
        .execute(store.pool())
        .await
        .unwrap();

        let alice_roles: Vec<(String,)> =
            sqlx::query_as("SELECT role_id FROM role_bindings WHERE user_id = ?")
                .bind("00000000-0000-4000-8000-000000000001")
                .fetch_all(store.pool())
                .await
                .unwrap();
        let bob_roles: Vec<(String,)> =
            sqlx::query_as("SELECT role_id FROM role_bindings WHERE user_id = ?")
                .bind("00000000-0000-4000-8000-000000000002")
                .fetch_all(store.pool())
                .await
                .unwrap();

        assert_eq!(alice_roles, vec![("owner".to_string(),)]);
        assert_eq!(bob_roles, vec![("operator".to_string(),)]);
    }

    // ---- Line-ending-independent checksums ---------------------------------

    fn embedded() -> Vec<Migration> {
        sqlx::migrate!("./migrations").iter().cloned().collect()
    }

    /// The embedded migrations as a checkout with the given line ending would
    /// embed them.
    fn as_checked_out(eol: &str) -> Vec<Migration> {
        embedded()
            .into_iter()
            .map(|m| {
                let sql = m.sql.as_str().replace('\r', "").replace('\n', eol);
                Migration::new(
                    m.version,
                    m.description,
                    m.migration_type,
                    AssertSqlSafe(sql).into_sql_str(),
                    m.no_tx,
                )
            })
            .collect()
    }

    fn checksums(migrations: &[Migration]) -> Vec<(i64, Vec<u8>)> {
        migrations
            .iter()
            .map(|m| (m.version, m.checksum.to_vec()))
            .collect()
    }

    async fn recorded(pool: &SqlitePool) -> Vec<(i64, Vec<u8>)> {
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    async fn set_checksum(pool: &SqlitePool, version: i64, checksum: &[u8]) {
        sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = ?")
            .bind(checksum)
            .bind(version)
            .execute(pool)
            .await
            .unwrap();
    }

    #[test]
    fn the_macro_stamps_migration_new_over_the_embedded_sql() {
        // Both checksums here are derived with `Migration::new`; this pins
        // that it is the function the `migrate!` macro stamped with.
        for m in embedded() {
            let rebuilt = Migration::new(
                m.version,
                m.description.clone(),
                m.migration_type,
                m.sql.clone(),
                m.no_tx,
            );
            assert_eq!(rebuilt.checksum, m.checksum, "migration {}", m.version);
        }
    }

    /// No checkout can stamp a different checksum: an LF and a CRLF checkout
    /// produce the same values, and those are sqlx's own checksums of the LF
    /// SQL, so every LF-stamped store keeps its hashes.
    #[test]
    fn the_checksum_does_not_depend_on_line_endings() {
        let lf = as_checked_out("\n");
        let from_lf = checksummed_without_cr(lf.iter());
        let from_crlf = checksummed_without_cr(as_checked_out("\r\n").iter());
        let from_this_checkout = checksummed_without_cr(embedded().iter());
        assert_eq!(checksums(&from_lf), checksums(&from_crlf));
        assert_eq!(checksums(&from_lf), checksums(&from_this_checkout));
        assert_eq!(checksums(&from_lf), checksums(&lf));
        // The SQL that runs is the embedded SQL, untouched.
        for (ours, theirs) in from_crlf.iter().zip(as_checked_out("\r\n")) {
            assert_eq!(ours.sql, theirs.sql);
        }
    }

    /// `crlf_checksum` is the value a CRLF checkout's macro stamped, whichever
    /// form this build embedded.
    #[test]
    fn crlf_checksum_is_what_a_crlf_checkout_stamped() {
        let stamped_by_crlf = as_checked_out("\r\n");
        for (m, crlf) in checksummed_without_cr(embedded().iter())
            .iter()
            .zip(&stamped_by_crlf)
        {
            assert_eq!(
                crlf_checksum(m),
                crlf.checksum.to_vec(),
                "migration {}",
                m.version
            );
            assert_ne!(
                crlf_checksum(m),
                m.checksum.to_vec(),
                "migration {}",
                m.version
            );
        }
        // From a build that embedded CRLF itself, the same value: what that
        // build's macro stamped.
        for m in &stamped_by_crlf {
            assert_eq!(
                crlf_checksum(m),
                m.checksum.to_vec(),
                "migration {}",
                m.version
            );
        }
    }

    /// The line breaks inside SQL string literals in `sql`, by line number.
    /// Single-quoted literals ('' escapes) and `--` comments only: a quote this
    /// does not understand makes it report too much, never too little.
    fn literal_line_breaks(sql: &str) -> Vec<usize> {
        let mut found = Vec::new();
        let (mut in_literal, mut line) = (false, 1);
        let mut rest = sql;
        while let Some(c) = rest.chars().next() {
            if !in_literal && rest.starts_with("--") {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                continue;
            }
            match c {
                '\'' => in_literal = !in_literal,
                '\n' => {
                    if in_literal {
                        found.push(line);
                    }
                    line += 1;
                }
                _ => {}
            }
            rest = &rest[c.len_utf8()..];
        }
        found
    }

    #[test]
    fn literal_line_breaks_cases() {
        for (sql, want) in [
            ("SELECT 'a';\n", vec![]),
            ("INSERT INTO t VALUES ('a\nb');\n", vec![1]),
            ("-- don't\nSELECT 1;\n", vec![]),
            ("SELECT 'it''s';\n", vec![]),
            ("SELECT 'x -- y';\nSELECT 1;\n", vec![]),
        ] {
            assert_eq!(literal_line_breaks(sql), want, "{sql:?}");
        }
    }

    /// Dropping `\r` from the checksum is safe only while no migration puts a
    /// line break inside a string literal: there a CRLF and an LF checkout
    /// would store different data under one checksum. A migration that needs
    /// one writes it as `char(10)`.
    #[test]
    fn no_migration_breaks_a_line_inside_a_string_literal() {
        for m in embedded() {
            assert_eq!(
                literal_line_breaks(m.sql.as_str()),
                Vec::<usize>::new(),
                "migration {} breaks a line inside a string literal",
                m.version
            );
        }
    }

    /// No version bound: a CRLF stamp on a migration added after this change
    /// (a Windows branch bundle cut from an older ref can still record one) is
    /// healed like any other, because equality with the CRLF form of the exact
    /// SQL is the whole proof.
    #[tokio::test]
    async fn a_crlf_stamp_on_a_later_migration_is_healed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let mut ours = checksummed_without_cr(embedded().iter());
        let later = checksummed_without_cr(
            [Migration::new(
                ours.last().unwrap().version + 1,
                "added after the change".into(),
                sqlx::migrate::MigrationType::Simple,
                "SELECT 1;\nSELECT 2;\n".into_sql_str(),
                false,
            )]
            .iter(),
        )
        .remove(0);
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
             VALUES (?, 'added after the change', 1, ?, 0)",
        )
        .bind(later.version)
        .bind(crlf_checksum(&later))
        .execute(store.pool())
        .await
        .unwrap();
        ours.push(later);

        let healed = heal_crlf_checksums(store.pool(), &ours).await.unwrap();
        assert_eq!(healed, vec![ours.last().unwrap().version]);
        assert_eq!(recorded(store.pool()).await, checksums(&ours));
    }

    #[tokio::test]
    async fn a_crlf_stamped_store_is_healed_once() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let ours = checksummed_without_cr(embedded().iter());
        for m in &ours {
            set_checksum(store.pool(), m.version, &crlf_checksum(m)).await;
        }

        let healed = heal_crlf_checksums(store.pool(), &ours).await.unwrap();
        assert_eq!(healed, ours.iter().map(|m| m.version).collect::<Vec<_>>());
        assert_eq!(recorded(store.pool()).await, checksums(&ours));

        let healed = heal_crlf_checksums(store.pool(), &ours).await.unwrap();
        assert!(healed.is_empty(), "{healed:?}");
    }

    #[tokio::test]
    async fn one_checksum_that_is_neither_writes_nothing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let ours = checksummed_without_cr(embedded().iter());
        set_checksum(store.pool(), ours[0].version, &crlf_checksum(&ours[0])).await;
        set_checksum(store.pool(), ours[2].version, &[0u8; 48]).await;
        let before = recorded(store.pool()).await;

        let healed = heal_crlf_checksums(store.pool(), &ours).await.unwrap();
        assert!(healed.is_empty(), "{healed:?}");
        assert_eq!(recorded(store.pool()).await, before);
    }

    /// An open with nothing to heal takes no write lock: with another
    /// connection holding one, it still answers at once rather than waiting
    /// out the busy timeout and failing the open.
    #[tokio::test]
    async fn nothing_to_heal_takes_no_write_lock() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let ours = checksummed_without_cr(embedded().iter());
        let mut writer = store.pool().acquire().await.unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut *writer)
            .await
            .unwrap();

        let healed = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            heal_crlf_checksums(store.pool(), &ours),
        )
        .await
        .expect("the heal waited on the write lock")
        .unwrap();
        assert!(healed.is_empty(), "{healed:?}");
        sqlx::query("ROLLBACK").execute(&mut *writer).await.unwrap();
    }

    #[tokio::test]
    async fn a_fresh_database_has_nothing_to_heal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(tmp.path().join("state.db"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        let healed = heal_crlf_checksums(&pool, &checksummed_without_cr(embedded().iter()))
            .await
            .unwrap();
        assert!(healed.is_empty(), "{healed:?}");
        let tables: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(tables, 0, "the heal must not create the table");
    }
}
