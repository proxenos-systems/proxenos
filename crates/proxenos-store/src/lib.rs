// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed persistence layer, migrations, and low-level helpers.
//!
//! Exposes:
//! - [`Store`] — wraps a [`sqlx::SqlitePool`], owns the state-dir lockfile,
//!   and applies the embedded migrations on open.
//! - [`StateLock`] — exclusive per-process lock on the state directory,
//!   backed by `flock(2)` on Unix.
//! - [`default_state_dir`] — resolves the canonical per-OS state directory.

#![deny(missing_docs)]

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::path::{Path, PathBuf};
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
    /// Filesystem or OS I/O error.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// Underlying SQLite / sqlx error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Migration application error.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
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
        let lock_path = state_dir.join("daemon.lock");

        #[cfg(unix)]
        {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(&lock_path)?;
            use rustix::fs::{FlockOperation, flock};
            use std::os::fd::AsFd;
            match flock(file.as_fd(), FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => Ok(Self { _file: file }),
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
        // 32), and dropping `_file` releases the lock. No `unsafe`, no `windows-sys`
        // dependency. (Discovered enabling the M12.3 Windows backend tests, which
        // open a real tempdir-backed `Store` via the canonical `Store::open` path.)
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            match std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .share_mode(0)
                .open(&lock_path)
            {
                Ok(file) => Ok(Self { _file: file }),
                Err(e) if e.raw_os_error() == Some(32) => Err(StoreError::AlreadyLocked),
                Err(e) => Err(StoreError::Io(e)),
            }
        }
    }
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
}

impl Store {
    /// Open or create a store rooted at `state_dir`.
    ///
    /// Creates the directory if needed and tightens it to mode `0o700` on
    /// Unix. Acquires the lockfile before touching the database, so the
    /// second concurrent opener fails fast with
    /// [`StoreError::AlreadyLocked`]. Opens `<state_dir>/state.db` with
    /// WAL journal mode, `synchronous = NORMAL`, foreign-key enforcement,
    /// and tightens the DB file to `0o600` on Unix. Applies all embedded
    /// migrations.
    pub async fn open(state_dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let state_dir = state_dir.as_ref().to_path_buf();

        std::fs::create_dir_all(&state_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700))?;
        }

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
            .connect_with(opts)
            .await?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600))?;
        }

        sqlx::migrate!("./migrations").run(&pool).await?;

        Ok(Self {
            pool,
            state_dir,
            _lock: lock,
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

#[cfg(test)]
mod tests {
    use super::*;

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
}

// measurement sample 5 (wide)
