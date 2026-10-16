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
use sqlx::migrate::{Migration, MigrationSource, Migrator};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::borrow::Cow;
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
    /// Filesystem or OS I/O error.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// Underlying SQLite / sqlx error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Migration application error.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// Windows (gortyn/phase-8 review W44): the state directory, or the
    /// `state.db` inside it, is not owner + SYSTEM only — the twin of the
    /// Unix `0700`/`0600`. Startup refuses rather than trust a store another
    /// account could have written.
    #[error(
        "{} is not in this daemon's custody: {found}. A Windows state directory must be \
         owned by this daemon's account ({account}) and grant exactly that account and \
         SYSTEM (S-1-5-18), nothing else (BUILTIN\\Administrators included), inherited by \
         everything beneath it; proxd sets that on a directory it creates. Migrate this one \
         by hand: make {account} its owner and replace its DACL with a protected one \
         granting {account} and SYSTEM full control, inherited by files and subfolders, \
         then check that state.db carries no other entry. Refusing to start on a store \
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
    /// Unix. On Windows (gortyn/phase-8 review W44) a directory it creates is
    /// owned by the daemon's account with a protected DACL granting exactly
    /// that account and SYSTEM, inherited by everything beneath it; an EMPTY
    /// existing directory only that account and the OS could have touched is
    /// given the same; any other existing directory, and a `state.db`, must
    /// already grant exactly those two, or the open refuses with
    /// [`StoreError::Custody`] naming the entry it found (the operator's
    /// threshold, 2026-10-16: `BUILTIN\Administrators` refuses too).
    /// Acquires the lockfile before touching the database, so the
    /// second concurrent opener fails fast with
    /// [`StoreError::AlreadyLocked`]. Opens `<state_dir>/state.db` with
    /// WAL journal mode, `synchronous = NORMAL`, foreign-key enforcement,
    /// and tightens the DB file to `0o600` on Unix. Applies all embedded
    /// migrations.
    ///
    /// A migration's checksum is computed over its SQL with every carriage
    /// return dropped, so it never depends on the checkout's line endings
    /// (sqlx 0.9's `ignored-chars = ["\r"]`, built here on 0.8). Before the
    /// migrations run, a recorded checksum that a CRLF checkout's raw hash
    /// produced (any Windows bundle built before this) is healed to that value,
    /// with one WARN naming the versions. The heal is all or nothing, and an
    /// open sqlx would refuse anyway (a checksum that differs in another way,
    /// an applied version this build does not embed, a failed migration)
    /// writes nothing and is refused as before. A healed store keeps CRLF in
    /// its stored schema text (`sqlite_master.sql`).
    pub async fn open(state_dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let state_dir = state_dir.as_ref().to_path_buf();

        #[cfg(not(windows))]
        std::fs::create_dir_all(&state_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(0o700))?;
        }
        // Before the lock file, the database or anything else is created in it.
        #[cfg(windows)]
        let _ = windows_custody::prepare_state_dir(&state_dir);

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

/// The Windows state directory's custody (gortyn/phase-8 review W44): the
/// glue between `Store::open` and `proxenos-ipc`'s ACL read/create/adopt. The
/// rule itself is `proxenos_ipc::state_custody`, platform-neutral and
/// table-tested on every lane.
#[cfg(windows)]
mod windows_custody {
    use super::StoreError;
    use proxenos_ipc::{StateObject, state_custody, state_dir_adoptable};
    use std::path::Path;

    /// Create `state_dir` in custody, adopt an empty untouched one, or check
    /// an existing one; then check `state.db` if it exists. `state.db` is
    /// checked as well as the directory because a child's own DACL is what
    /// Windows enforces (every account holds the bypass-traverse privilege):
    /// a store left loose by an earlier ACL keeps its entries whatever the
    /// directory says now. Other children inherit from the directory once it
    /// is in custody; a hand migration covers the ones that predate it.
    pub(super) fn prepare_state_dir(state_dir: &Path) -> Result<(), StoreError> {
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

        let security = proxenos_ipc::read_object_security(state_dir)?;
        if let Err(violation) = state_custody(&security, &account, StateObject::Directory) {
            let empty = is_empty(state_dir)?;
            if !state_dir_adoptable(&security, &account, empty) {
                return Err(refused(state_dir, violation.to_string()));
            }
            proxenos_ipc::adopt_owner_only_dir(state_dir, &account)?;
            let adopted = proxenos_ipc::read_object_security(state_dir)?;
            state_custody(&adopted, &account, StateObject::Directory)
                .map_err(|violation| refused(state_dir, violation.to_string()))?;
            // Nothing may have arrived between the emptiness check and the
            // DACL change: only the account and the OS could write it, but a
            // child created in that gap would not be vouched for.
            if !is_empty(state_dir)? {
                return Err(refused(
                    state_dir,
                    "it gained an entry while it was being taken into custody".to_string(),
                ));
            }
            tracing::info!(
                state_dir = %state_dir.display(),
                "took an empty state directory into custody: owned by this account, \
                 granting only it and SYSTEM"
            );
        }

        let db = state_dir.join("state.db");
        if std::fs::symlink_metadata(&db).is_ok() {
            let security = proxenos_ipc::read_object_security(&db)?;
            state_custody(&security, &account, StateObject::Database)
                .map_err(|violation| refused(&db, violation.to_string()))?;
        }
        Ok(())
    }

    fn is_empty(dir: &Path) -> Result<bool, StoreError> {
        Ok(std::fs::read_dir(dir)?.next().is_none())
    }
}

/// The embedded migrations, each with its checksum recomputed over its SQL with
/// every `\r` dropped; the SQL that runs is unchanged.
///
/// sqlx 0.8 checksums the embedded bytes, so a CRLF checkout (an autocrlf
/// Windows clone) and an LF one stamp different checksums for the same SQL and
/// refuse each other's stores. This is the semantics of sqlx 0.9's
/// `[migrate] ignored-chars = ["\r"]`, so adopting that on an upgrade changes
/// no recorded checksum. For LF SQL, every store this repo has ever stamped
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
                Cow::Owned(m.sql.replace('\r', "")),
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

/// The checksum sqlx 0.8 stamped for `m` from a CRLF checkout: `Sha384` of its
/// SQL with every line ending CRLF. The migrations hold no bare CR (they are LF
/// in the index under `*.sql text eol=lf`), so this is exactly the autocrlf
/// smudge of the committed bytes, whichever form this build embedded.
fn crlf_checksum(m: &Migration) -> Vec<u8> {
    let crlf = m.sql.replace('\r', "").replace('\n', "\r\n");
    Migration::new(
        m.version,
        m.description.clone(),
        m.migration_type,
        Cow::Owned(crlf),
        m.no_tx,
    )
    .checksum
    .into_owned()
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
            proxenos_ipc::state_custody(&read, &account, object),
            Ok(()),
            "{}: {read:?}",
            path.display()
        );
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
        custody(&dir.join("state.db"), proxenos_ipc::StateObject::Database);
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
        match Store::open(&dir).await {
            Err(StoreError::Custody { path, found, .. }) => {
                assert_eq!(path, dir.join("state.db"));
                assert!(found.contains("S-1-1-0"), "{found}");
            }
            Err(other) => panic!("expected a custody refusal, got {other}"),
            Ok(_) => panic!("expected a custody refusal, got an open store"),
        }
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
                let sql = m.sql.replace('\r', "").replace('\n', eol);
                Migration::new(
                    m.version,
                    m.description,
                    m.migration_type,
                    Cow::Owned(sql),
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
                literal_line_breaks(&m.sql),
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
                Cow::Borrowed("added after the change"),
                sqlx::migrate::MigrationType::Simple,
                Cow::Borrowed("SELECT 1;\nSELECT 2;\n"),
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
