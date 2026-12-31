// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed implementation of [`crate::AuditLog`].

use crate::hash::{HashInput, compute_entry_hash};
use crate::{
    AuditEntry, AuditError, AuditEvent, AuditLog, AuditPage, AuditQuery, ChainVerification,
    GENESIS_HASH, PageCut, RETIRED_KINDS, genesis_hash_input,
};
use async_trait::async_trait;
use futures_util::TryStreamExt as _;
use proxenos_types::{SandboxId, SessionId, TaskId, UserId, hex};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::Mutex;
use uuid::Uuid;

const SELECT_COLUMNS: &str = "id, sequence, timestamp, event_kind, \
     actor_user, actor_session, actor_task, actor_sandbox, payload, \
     prev_hash, entry_hash";

#[derive(sqlx::FromRow, Debug)]
struct AuditRow {
    id: String,
    sequence: i64,
    timestamp: String,
    event_kind: String,
    actor_user: Option<String>,
    actor_session: Option<String>,
    actor_task: Option<String>,
    actor_sandbox: Option<String>,
    payload: Vec<u8>,
    prev_hash: Vec<u8>,
    entry_hash: Vec<u8>,
}

/// SQLite-backed audit log. Serializes appends through a Tokio mutex and
/// uses `BEGIN IMMEDIATE` so each append is a single SQLite write
/// transaction.
pub struct SqliteAuditLog {
    pool: SqlitePool,
    write_lock: Mutex<()>,
}

impl SqliteAuditLog {
    /// Construct a new audit log over `pool`. Verifies that the stored
    /// genesis row's `entry_hash` matches [`GENESIS_HASH`]; panics on
    /// mismatch (either the migration literal and the const have drifted
    /// out of sync, or the row has been tampered with at install time).
    pub async fn open(pool: SqlitePool) -> Result<Self, AuditError> {
        debug_assert_eq!(
            compute_entry_hash(&genesis_hash_input()),
            GENESIS_HASH,
            "GENESIS_HASH does not match compute_entry_hash(genesis_hash_input()); \
             hash-format drift — do not ship"
        );

        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT entry_hash FROM audit_entries WHERE sequence = 0")
                .fetch_one(&pool)
                .await?;

        if stored.as_slice() != GENESIS_HASH {
            panic!(
                "genesis audit row's stored entry_hash does not match GENESIS_HASH. \
                 Either the genesis entry_hash literal in \
                 proxenos-store/migrations/0001_initial.sql is out of sync with the \
                 const, or the row has been tampered with. \
                 stored = {}, expected = {}",
                hex(&stored),
                hex(&GENESIS_HASH),
            );
        }

        Ok(Self {
            pool,
            write_lock: Mutex::new(()),
        })
    }
}

fn parse_actor<T>(
    s: Option<&str>,
    sequence: u64,
    wrap: fn(Uuid) -> T,
) -> Result<Option<T>, AuditError> {
    match s {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(raw)
            .map(wrap)
            .map(Some)
            .map_err(|_| AuditError::ChainBroken(sequence)),
    }
}

impl AuditRow {
    fn into_entry(self) -> Result<AuditEntry, AuditError> {
        let seq_u64 = self.sequence as u64;
        Ok(AuditEntry {
            id: Uuid::parse_str(&self.id).map_err(|_| AuditError::ChainBroken(seq_u64))?,
            sequence: seq_u64,
            timestamp: OffsetDateTime::parse(&self.timestamp, &Rfc3339)
                .map_err(|_| AuditError::ChainBroken(seq_u64))?,
            event_kind: self.event_kind,
            actor_user: parse_actor(self.actor_user.as_deref(), seq_u64, UserId)?,
            actor_session: parse_actor(self.actor_session.as_deref(), seq_u64, SessionId)?,
            actor_task: parse_actor(self.actor_task.as_deref(), seq_u64, TaskId)?,
            actor_sandbox: parse_actor(self.actor_sandbox.as_deref(), seq_u64, SandboxId)?,
            payload: self.payload,
        })
    }

    fn as_hash_input(&self, prev_hash: [u8; 32]) -> Result<HashInput<'_>, AuditError> {
        let seq_u64 = self.sequence as u64;
        Ok(HashInput {
            sequence: seq_u64,
            timestamp: &self.timestamp,
            event_kind: &self.event_kind,
            actor_user: parse_actor(self.actor_user.as_deref(), seq_u64, UserId)?,
            actor_session: parse_actor(self.actor_session.as_deref(), seq_u64, SessionId)?,
            actor_task: parse_actor(self.actor_task.as_deref(), seq_u64, TaskId)?,
            actor_sandbox: parse_actor(self.actor_sandbox.as_deref(), seq_u64, SandboxId)?,
            payload: &self.payload,
            prev_hash,
        })
    }
}

/// The entries of `filter`, oldest first.
///
/// The indexes on the kind and the actors do not give this order, so under those filters
/// SQLite sorts. It sorts the sequence numbers alone, and each entry is then read by its
/// number: a sort of whole entries copies their payloads too, to the disk if they do not
/// fit into SQLite's cache, before the first one comes.
fn select(filter: &AuditQuery) -> QueryBuilder<Sqlite> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT ");
    qb.push(SELECT_COLUMNS);
    qb.push(" FROM (SELECT sequence AS s FROM audit_entries WHERE 1=1");

    if let Some(seq) = filter.since_sequence {
        // EXCLUSIVE (`>`), as `AuditQuery::since_sequence`'s own doc states
        // and as BOTH cursor consumers assume — each advances to the LAST
        // sequence received and re-queries, so an inclusive bound
        // re-delivers the cursor entry on every poll. The `as i64` cast is
        // deliberate and unchanged (sqlite has no unsigned type; the
        // column is signed and monotonic from 0 — the genesis row, inserted
        // with `sequence` literal 0 by
        // `proxenos-store/migrations/0001_initial.sql`).
        qb.push(" AND sequence > ").push_bind(seq as i64);
    }
    if let Some(kind) = filter.event_kind.as_deref() {
        qb.push(" AND event_kind = ").push_bind(kind.to_string());
    }
    if let Some(user) = filter.actor_user {
        qb.push(" AND actor_user = ").push_bind(user.0.to_string());
    }
    if let Some(session) = filter.actor_session {
        qb.push(" AND actor_session = ")
            .push_bind(session.0.to_string());
    }
    if let Some(task) = filter.actor_task {
        qb.push(" AND actor_task = ").push_bind(task.0.to_string());
    }
    if let Some(sandbox) = filter.actor_sandbox {
        qb.push(" AND actor_sandbox = ")
            .push_bind(sandbox.0.to_string());
    }
    // Always a limit, -1 for none: without one SQLite merges the two parts and sorts whole
    // entries again. CROSS JOIN keeps the numbers first.
    qb.push(" ORDER BY sequence ASC LIMIT ")
        .push_bind(filter.limit.map_or(-1, i64::from));
    qb.push(") AS k CROSS JOIN audit_entries AS a ON a.sequence = k.s ORDER BY k.s ASC");
    qb
}

#[async_trait]
impl AuditLog for SqliteAuditLog {
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError> {
        // Before the lock and the transaction: a refused kind takes no
        // sequence number and leaves the chain as it was.
        if RETIRED_KINDS.contains(&event.kind.as_str()) {
            return Err(AuditError::RetiredKind(event.kind));
        }
        let _guard = self.write_lock.lock().await;

        // A `Transaction` guard (not a raw BEGIN on a pooled connection): if
        // this future is dropped mid-append — task abort, select! losing arm —
        // Drop queues a ROLLBACK, so the next borrower finds no transaction.
        // sqlx makes the guard before it sends the BEGIN, so that holds inside
        // `begin_with` too. Were a transaction left open all the same, the
        // store's pool closes the connection (`Store::open`'s `after_release`).
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        // Keep append_inner's Err path distinct from commit/rollback so we
        // always try to roll back if anything inside failed.
        let result = append_inner(&mut tx, event).await;

        match &result {
            Ok(_) => {
                tx.commit().await?;
            }
            Err(_) => {
                let _ = tx.rollback().await;
            }
        }
        result
    }

    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError> {
        let rows: Vec<AuditRow> = select(&filter)
            .build_query_as::<AuditRow>()
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(AuditRow::into_entry).collect()
    }

    async fn query_page(
        &self,
        filter: AuditQuery,
        max_bytes: usize,
    ) -> Result<AuditPage, AuditError> {
        let mut cut = PageCut::new(filter.limit.unwrap_or(u32::MAX), max_bytes);
        // One row more than the limit, in the same read: whether it is there is `more`.
        let one_more = AuditQuery {
            limit: filter.limit.map(|limit| limit.saturating_add(1)),
            ..filter
        };
        let mut query = select(&one_more);
        let mut rows = query.build_query_as::<AuditRow>().fetch(&self.pool);
        while let Some(row) = rows.try_next().await? {
            if !cut.take(row.into_entry()?) {
                break;
            }
        }
        Ok(cut.page)
    }

    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError> {
        let max_seq: Option<i64> = sqlx::query_scalar("SELECT MAX(sequence) FROM audit_entries")
            .fetch_one(&self.pool)
            .await?;

        let max_seq = match max_seq {
            Some(s) => s as u64,
            None => {
                return Ok(ChainVerification {
                    valid: true,
                    entries_checked: 0,
                    first_invalid_sequence: None,
                });
            }
        };

        let start_seq = if fast && max_seq >= 1000 {
            max_seq - 999
        } else {
            0
        };

        let mut prev_hash: [u8; 32] = if start_seq == 0 {
            [0u8; 32]
        } else {
            let raw: Vec<u8> =
                sqlx::query_scalar("SELECT entry_hash FROM audit_entries WHERE sequence = ?")
                    .bind((start_seq - 1) as i64)
                    .fetch_one(&self.pool)
                    .await?;
            raw.try_into()
                .map_err(|_| AuditError::ChainBroken(start_seq - 1))?
        };

        let sql = format!(
            "SELECT {SELECT_COLUMNS} FROM audit_entries WHERE sequence >= ? ORDER BY sequence ASC"
        );
        let rows: Vec<AuditRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(start_seq as i64)
            .fetch_all(&self.pool)
            .await?;

        let mut entries_checked = 0u64;
        for row in rows {
            let seq_u64 = row.sequence as u64;

            if row.prev_hash.as_slice() != prev_hash {
                return Ok(ChainVerification {
                    valid: false,
                    entries_checked,
                    first_invalid_sequence: Some(seq_u64),
                });
            }

            let input = row.as_hash_input(prev_hash)?;
            let computed = compute_entry_hash(&input);

            if computed.as_slice() != row.entry_hash.as_slice() {
                return Ok(ChainVerification {
                    valid: false,
                    entries_checked,
                    first_invalid_sequence: Some(seq_u64),
                });
            }

            prev_hash = computed;
            entries_checked += 1;
        }

        Ok(ChainVerification {
            valid: true,
            entries_checked,
            first_invalid_sequence: None,
        })
    }
}

async fn append_inner(
    conn: &mut SqliteConnection,
    event: AuditEvent,
) -> Result<AuditEntry, AuditError> {
    let prev_row: (i64, Vec<u8>) = sqlx::query_as(
        "SELECT sequence, entry_hash FROM audit_entries ORDER BY sequence DESC LIMIT 1",
    )
    .fetch_one(&mut *conn)
    .await?;

    let sequence = (prev_row.0 as u64) + 1;
    let prev_hash: [u8; 32] = prev_row
        .1
        .try_into()
        .map_err(|_| AuditError::ChainBroken(sequence - 1))?;

    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("Rfc3339 formatter cannot fail on a valid OffsetDateTime");

    // Formatter-drift trap: the bytes hashed must equal the bytes stored.
    debug_assert_eq!(
        OffsetDateTime::parse(&timestamp, &Rfc3339)
            .expect("just-emitted Rfc3339 must parse")
            .format(&Rfc3339)
            .expect("re-format must not fail"),
        timestamp,
        "Rfc3339 formatter round-trip drift"
    );

    let id = Uuid::now_v7();

    let entry_hash = compute_entry_hash(&HashInput {
        sequence,
        timestamp: &timestamp,
        event_kind: &event.kind,
        actor_user: event.actor_user,
        actor_session: event.actor_session,
        actor_task: event.actor_task,
        actor_sandbox: event.actor_sandbox,
        payload: &event.payload,
        prev_hash,
    });

    sqlx::query(
        "INSERT INTO audit_entries (\
           id, sequence, timestamp, event_kind, \
           actor_user, actor_session, actor_task, actor_sandbox, \
           payload, prev_hash, entry_hash\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id.to_string())
    .bind(sequence as i64)
    .bind(&timestamp)
    .bind(&event.kind)
    .bind(event.actor_user.map(|u| u.0.to_string()))
    .bind(event.actor_session.map(|s| s.0.to_string()))
    .bind(event.actor_task.map(|t| t.0.to_string()))
    .bind(event.actor_sandbox.map(|s| s.0.to_string()))
    .bind(&event.payload)
    .bind(&prev_hash[..])
    .bind(&entry_hash[..])
    .execute(&mut *conn)
    .await?;

    Ok(AuditEntry {
        id,
        sequence,
        timestamp: OffsetDateTime::parse(&timestamp, &Rfc3339)
            .expect("just-emitted Rfc3339 must parse"),
        event_kind: event.kind,
        actor_user: event.actor_user,
        actor_session: event.actor_session,
        actor_task: event.actor_task,
        actor_sandbox: event.actor_sandbox,
        payload: event.payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_store::Store;
    use tempfile::TempDir;

    /// Hold all three in declaration order so drop order is: log, store, tmp —
    /// pool connections close before the temp dir (and its DB file) is removed.
    async fn fresh_log() -> (SqliteAuditLog, Store, TempDir) {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let log = SqliteAuditLog::open(store.pool().clone()).await.unwrap();
        (log, store, tmp)
    }

    fn sample_event(kind: &str) -> AuditEvent {
        AuditEvent {
            kind: kind.to_string(),
            actor_user: None,
            actor_session: None,
            actor_task: None,
            actor_sandbox: None,
            payload: Vec::new(),
        }
    }

    /// The chain's tail as stored: its sequence and entry hash.
    async fn tail(log: &SqliteAuditLog) -> (i64, Vec<u8>) {
        sqlx::query_as(
            "SELECT sequence, entry_hash FROM audit_entries ORDER BY sequence DESC LIMIT 1",
        )
        .fetch_one(&log.pool)
        .await
        .unwrap()
    }

    /// The retired-kind rule's check (docs/architecture/invariants.md, Audit &
    /// identity): `append` refuses every kind in `RETIRED_KINDS` with
    /// `RetiredKind` naming it, writes nothing, takes no sequence number (the
    /// next live append lands at tail + 1), and leaves the chain valid.
    #[tokio::test]
    async fn append_refuses_a_retired_kind_and_leaves_the_chain_unchanged() {
        let (log, _store, _tmp) = fresh_log().await;
        log.append(sample_event("before.refusal")).await.unwrap();
        assert!(!RETIRED_KINDS.is_empty());
        for kind in RETIRED_KINDS {
            let before = tail(&log).await;
            let err = log.append(sample_event(kind)).await.unwrap_err();
            assert!(
                matches!(&err, AuditError::RetiredKind(k) if k == kind),
                "append of retired {kind} must be refused as RetiredKind, got {err:?}"
            );
            assert_eq!(
                tail(&log).await,
                before,
                "a refused {kind} changed the chain"
            );
        }
        let (last, _) = tail(&log).await;
        let next = log.append(sample_event("after.refusal")).await.unwrap();
        assert_eq!(
            next.sequence,
            last as u64 + 1,
            "a refusal took a sequence number"
        );
        let v = log.verify_chain(false).await.unwrap();
        assert!(v.valid, "chain must stay valid: {v:?}");
        assert_eq!(v.entries_checked, 3, "genesis + the two live appends only");
    }

    /// The best-effort path on a retired kind: `append_or_log` returns (it logs
    /// the refusal at ERROR) and no row is written.
    #[tokio::test]
    async fn append_or_log_on_a_retired_kind_writes_nothing() {
        use crate::AuditLogExt;
        let (log, _store, _tmp) = fresh_log().await;
        for kind in RETIRED_KINDS {
            let before = tail(&log).await;
            log.append_or_log(sample_event(kind)).await;
            assert_eq!(
                tail(&log).await,
                before,
                "append_or_log wrote a retired {kind}"
            );
        }
        let entries = log.query(AuditQuery::default()).await.unwrap();
        assert_eq!(entries.len(), 1, "only the genesis row: {entries:?}");
    }

    /// `append_or_log` logs a refused retired kind with its own text, at ERROR
    /// and with the kind, never as the generic loss line: the refusal is a
    /// code bug, not a lost record.
    #[tokio::test]
    async fn append_or_log_logs_a_refused_retired_kind_with_its_own_text() {
        use crate::AuditLogExt;
        let (log, _store, _tmp) = fresh_log().await;
        let out = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global: a global install panics under a
        // shared-process runner, and a global sink would read other tests' lines.
        let subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(out.reopen().unwrap())
                .finish(),
        );
        for kind in RETIRED_KINDS {
            log.append_or_log(sample_event(kind)).await;
        }
        drop(subscriber);
        let text = std::fs::read_to_string(out.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines.len(),
            RETIRED_KINDS.len(),
            "one line per kind: {lines:#?}"
        );
        for kind in RETIRED_KINDS {
            assert!(
                lines
                    .iter()
                    .any(|line| line.trim_start().starts_with("ERROR")
                        && line.contains(
                            "audit append REFUSED: the kind is retired (a code bug); no row written"
                        )
                        && line.contains(&format!("kind={kind}"))),
                "no REFUSED line at ERROR for {kind}: {lines:#?}"
            );
        }
    }

    /// A row of a retired kind already in the store (an older build wrote it,
    /// here by raw SQL with a correct hash) still reads through `query` and
    /// still verifies: the refusal is on the write step only.
    #[tokio::test]
    async fn a_stored_retired_kind_row_still_reads_and_verifies() {
        let (log, _store, _tmp) = fresh_log().await;
        for kind in RETIRED_KINDS {
            let (seq, prev) = tail(&log).await;
            let sequence = seq as u64 + 1;
            let prev_hash: [u8; 32] = prev.try_into().unwrap();
            let timestamp = "2026-01-01T00:00:00Z";
            let payload = b"old build".to_vec();
            let entry_hash = compute_entry_hash(&HashInput {
                sequence,
                timestamp,
                event_kind: kind,
                actor_user: None,
                actor_session: None,
                actor_task: None,
                actor_sandbox: None,
                payload: &payload,
                prev_hash,
            });
            sqlx::query(
                "INSERT INTO audit_entries (\
                   id, sequence, timestamp, event_kind, payload, prev_hash, entry_hash\
                 ) VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(Uuid::now_v7().to_string())
            .bind(sequence as i64)
            .bind(timestamp)
            .bind(*kind)
            .bind(&payload)
            .bind(&prev_hash[..])
            .bind(&entry_hash[..])
            .execute(&log.pool)
            .await
            .unwrap();
        }
        for kind in RETIRED_KINDS {
            let rows = log
                .query(AuditQuery {
                    event_kind: Some((*kind).to_string()),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(rows.len(), 1, "the stored {kind} row must read");
            assert_eq!(rows[0].payload, b"old build");
        }
        let v = log.verify_chain(false).await.unwrap();
        assert!(v.valid, "a stored retired-kind row must verify: {v:?}");
        assert_eq!(v.entries_checked, 1 + RETIRED_KINDS.len() as u64);
    }

    #[tokio::test]
    async fn open_accepts_a_fresh_store_with_pristine_genesis() {
        let tmp = TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let _log = SqliteAuditLog::open(store.pool().clone()).await.unwrap();
    }

    #[tokio::test]
    async fn append_and_query_in_order() {
        let (log, _store, _tmp) = fresh_log().await;

        for i in 0..3 {
            log.append(sample_event(&format!("test.event.{i}")))
                .await
                .unwrap();
        }

        let entries = log.query(AuditQuery::default()).await.unwrap();
        // 1 genesis + 3 appended = 4
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].event_kind, "genesis");
        assert_eq!(entries[1].event_kind, "test.event.0");
        assert_eq!(entries[2].event_kind, "test.event.1");
        assert_eq!(entries[3].event_kind, "test.event.2");
    }

    #[tokio::test]
    async fn verify_chain_accepts_valid_chain() {
        let (log, _store, _tmp) = fresh_log().await;
        for i in 0..5 {
            log.append(sample_event(&format!("k{i}"))).await.unwrap();
        }
        let v = log.verify_chain(false).await.unwrap();
        assert!(v.valid, "chain should be valid: {v:?}");
        assert_eq!(v.entries_checked, 6);
        assert_eq!(v.first_invalid_sequence, None);
    }

    #[tokio::test]
    async fn verify_chain_detects_payload_tampering() {
        let (log, _store, _tmp) = fresh_log().await;
        for i in 0..3 {
            log.append(sample_event(&format!("k{i}"))).await.unwrap();
        }
        // Direct-SQL tamper at sequence 2.
        sqlx::query("UPDATE audit_entries SET payload = ? WHERE sequence = 2")
            .bind(b"tampered".to_vec())
            .execute(&log.pool)
            .await
            .unwrap();

        let v = log.verify_chain(false).await.unwrap();
        assert!(!v.valid);
        assert_eq!(v.first_invalid_sequence, Some(2));
    }

    #[tokio::test]
    async fn query_filter_by_event_kind() {
        let (log, _store, _tmp) = fresh_log().await;
        log.append(sample_event("a.x")).await.unwrap();
        log.append(sample_event("b.y")).await.unwrap();
        log.append(sample_event("a.z")).await.unwrap();

        let entries = log
            .query(AuditQuery {
                event_kind: Some("a.x".to_string()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].event_kind, "a.x");
    }

    #[tokio::test]
    async fn query_filter_by_since_sequence_and_limit() {
        let (log, _store, _tmp) = fresh_log().await;
        for i in 0..5 {
            log.append(sample_event(&format!("k{i}"))).await.unwrap();
        }

        let entries = log
            .query(AuditQuery {
                since_sequence: Some(3),
                limit: Some(2),
                ..Default::default()
            })
            .await
            .unwrap();

        // EXCLUSIVE: sequence 3 is the cursor the caller already has.
        // This test pinned the inclusive reading until the repo-correctness
        // hardening pass (R10b); flipping it IS the regression evidence.
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].sequence, 4);
        assert_eq!(entries[1].sequence, 5);
    }

    /// The cursor-consumer contract, stated as the loop both consumers run:
    /// page, advance to the LAST sequence received, page again. Under the old
    /// inclusive `>=` every poll re-delivered the cursor entry, so the pages
    /// overlapped by exactly one row — and `PoolsPane`'s keyed `{#each}` threw
    /// `each_key_duplicate` on the second poll.
    #[tokio::test]
    async fn paging_by_the_last_sequence_never_re_delivers_a_row() {
        let (log, _store, _tmp) = fresh_log().await;
        for i in 0..6 {
            log.append(sample_event(&format!("k{i}"))).await.unwrap();
        }

        let mut seen: Vec<u64> = Vec::new();
        let mut cursor: Option<u64> = None;
        // Bounded: an INCLUSIVE bound makes this loop non-terminating once the
        // cursor reaches the tail (the last page keeps re-delivering the cursor
        // row forever). Fail fast and say why rather than hanging the gate.
        for _ in 0..20 {
            let page = log
                .query(AuditQuery {
                    since_sequence: cursor,
                    limit: Some(2),
                    ..Default::default()
                })
                .await
                .unwrap();
            if page.is_empty() {
                break;
            }
            cursor = Some(page.last().unwrap().sequence);
            seen.extend(page.iter().map(|e| e.sequence));
            assert!(
                seen.len() <= 7,
                "the cursor is not advancing past rows — an INCLUSIVE lower \
                 bound re-delivers the cursor entry on every poll: {seen:?}"
            );
        }

        // 0 is the genesis row — inserted by
        // `proxenos-store/migrations/0001_initial.sql`, and only VERIFIED (not
        // written) by `SqliteAuditLog::open`.
        assert_eq!(
            seen,
            vec![0, 1, 2, 3, 4, 5, 6],
            "every row exactly once, in order — no duplicate keys for a keyed \
             consumer to choke on"
        );
    }

    /// Entries of kind `k` with payloads of these sizes, after the genesis row.
    async fn log_of(sizes: &[usize]) -> (SqliteAuditLog, Store, TempDir) {
        let (log, store, tmp) = fresh_log().await;
        for size in sizes {
            let event = AuditEvent {
                payload: vec![7; *size],
                ..sample_event("k")
            };
            log.append(event).await.unwrap();
        }
        (log, store, tmp)
    }

    fn of_kind_k(limit: Option<u32>) -> AuditQuery {
        AuditQuery {
            limit,
            event_kind: Some("k".into()),
            ..Default::default()
        }
    }

    /// A page ends at the caller's limit or before the first entry that does not fit,
    /// and `more` is true exactly when an entry follows it. An entry too large for any
    /// page comes without its payload, whose size it gives.
    #[tokio::test]
    async fn a_page_ends_at_either_bound_and_says_whether_entries_follow() {
        // What an entry of ten payload bytes counts.
        const ONE: usize = crate::ENTRY_FRAME_BYTES + 1 + 10;
        let small = [10, 10, 10];
        let large = [10, ONE * 3, 10];
        for (at, sizes, limit, max_bytes, rows, more, left_out) in [
            ("no entry", &[][..], Some(5), ONE, 0, false, None),
            (
                "the limit exactly",
                &small[..],
                Some(3),
                ONE * 9,
                3,
                false,
                None,
            ),
            (
                "one entry over it",
                &small[..],
                Some(2),
                ONE * 9,
                2,
                true,
                None,
            ),
            ("no limit", &small[..], None, ONE * 9, 3, false, None),
            (
                "the bytes exactly",
                &small[..],
                Some(9),
                ONE * 3,
                3,
                false,
                None,
            ),
            (
                "one byte too few",
                &small[..],
                Some(9),
                ONE * 3 - 1,
                2,
                true,
                None,
            ),
            (
                "one too large",
                &large[..],
                Some(9),
                ONE * 3,
                3,
                false,
                Some(ONE * 3),
            ),
            (
                "one too large at the limit",
                &large[..],
                Some(2),
                ONE * 3,
                2,
                true,
                Some(ONE * 3),
            ),
        ] {
            let (log, _store, _tmp) = log_of(sizes).await;
            let page = log.query_page(of_kind_k(limit), max_bytes).await.unwrap();
            assert_eq!((page.rows.len(), page.more), (rows, more), "{at}");
            for (n, row) in page.rows.iter().enumerate() {
                assert_eq!(row.entry.sequence, n as u64 + 1, "{at}");
                let gone = left_out.filter(|_| n == 1);
                assert_eq!(
                    row.payload_bytes_left_out,
                    gone.map(|size| size as u64),
                    "{at}"
                );
                let payload = if gone.is_some() { 0 } else { sizes[n] };
                assert_eq!(row.entry.payload.len(), payload, "{at}");
            }
        }
    }

    /// No row is decoded after the first entry that does not fit: one that cannot be
    /// decoded stands behind it here, and does not fail the page.
    #[tokio::test]
    async fn a_full_page_reads_no_further_row() {
        const TWO: usize = (crate::ENTRY_FRAME_BYTES + 1 + 10) * 2;
        let (log, _store, _tmp) = log_of(&[10, 10, 10]).await;
        sqlx::query(
            "INSERT INTO audit_entries (\
               id, sequence, timestamp, event_kind, payload, prev_hash, entry_hash\
             ) VALUES ('no-uuid', 4, '2026-01-01T00:00:00Z', 'k', ?, ?, ?)",
        )
        .bind(Vec::<u8>::new())
        .bind(vec![0u8; 32])
        .bind(vec![0u8; 32])
        .execute(&log.pool)
        .await
        .unwrap();
        let whole = log.query_page(of_kind_k(None), TWO * 9).await;
        assert!(
            matches!(whole, Err(AuditError::ChainBroken(4))),
            "{whole:?}"
        );

        let page = log.query_page(of_kind_k(None), TWO).await.unwrap();
        assert_eq!((page.rows.len(), page.more), (2, true));
    }

    /// Under no filter does SQLite sort whole entries: a sort at the top level of its plan
    /// copies whole entries, payload and all, before it gives the first. Asked of
    /// the SQLite that is built in.
    #[tokio::test]
    async fn no_filter_sorts_whole_entries() {
        let (log, _store, _tmp) = fresh_log().await;
        let id = Uuid::nil();
        let mut sorted = Vec::new();
        for (at, filter) in [
            ("none", AuditQuery::default()),
            ("kind", of_kind_k(None)),
            (
                "user",
                AuditQuery {
                    actor_user: Some(UserId(id)),
                    ..Default::default()
                },
            ),
            (
                "session",
                AuditQuery {
                    actor_session: Some(SessionId(id)),
                    ..Default::default()
                },
            ),
            (
                "task",
                AuditQuery {
                    actor_task: Some(TaskId(id)),
                    ..Default::default()
                },
            ),
            (
                "sandbox",
                AuditQuery {
                    actor_sandbox: Some(SandboxId(id)),
                    ..Default::default()
                },
            ),
            (
                "kind and task after a cursor",
                AuditQuery {
                    since_sequence: Some(3),
                    actor_task: Some(TaskId(id)),
                    ..of_kind_k(None)
                },
            ),
        ] {
            for limit in [None, Some(5)] {
                let filter = AuditQuery {
                    limit,
                    ..filter.clone()
                };
                let sql = format!("EXPLAIN QUERY PLAN {}", select(&filter).into_string());
                let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                    .fetch_all(&log.pool)
                    .await
                    .unwrap();
                let top: Vec<&str> = plan
                    .iter()
                    .filter(|(_, parent, _, _)| *parent == 0)
                    .map(|(_, _, _, detail)| detail.as_str())
                    .collect();
                assert!(!top.is_empty(), "{at}, limit {limit:?}: no plan");
                if top.iter().any(|step| step.contains("TEMP B-TREE")) {
                    sorted.push((at, limit));
                }
            }
        }
        assert!(sorted.is_empty(), "whole entries are sorted: {sorted:?}");
    }

    /// The entries that fit come by their sequence, not in the order in which they were
    /// written: here the newest was written first.
    #[tokio::test]
    async fn entries_come_by_sequence_under_a_kind_a_task_a_cursor_and_a_limit() {
        let (log, _store, _tmp) = fresh_log().await;
        let task = TaskId(Uuid::now_v7());
        for sequence in (1..=10i64).rev() {
            sqlx::query(
                "INSERT INTO audit_entries (\
                   id, sequence, timestamp, event_kind, actor_task, payload, prev_hash, entry_hash\
                 ) VALUES (?, ?, '2026-01-01T00:00:00Z', ?, ?, ?, ?, ?)",
            )
            .bind(Uuid::now_v7().to_string())
            .bind(sequence)
            .bind(if sequence % 3 == 0 { "other" } else { "k" })
            .bind((sequence % 2 == 0).then(|| task.0.to_string()))
            .bind(vec![sequence as u8])
            .bind(vec![0u8; 32])
            .bind(vec![0u8; 32])
            .execute(&log.pool)
            .await
            .unwrap();
        }
        let both = AuditQuery {
            since_sequence: Some(2),
            actor_task: Some(task),
            ..of_kind_k(None)
        };
        for (at, filter, want) in [
            ("the kind", of_kind_k(None), &[1, 2, 4, 5, 7, 8, 10][..]),
            ("the kind, a limit", of_kind_k(Some(3)), &[1, 2, 4]),
            ("two filters after a cursor", both.clone(), &[4, 8, 10]),
            (
                "the same, a limit",
                AuditQuery {
                    limit: Some(2),
                    ..both
                },
                &[4, 8],
            ),
            (
                "no filter, a limit",
                AuditQuery {
                    limit: Some(4),
                    ..Default::default()
                },
                &[0, 1, 2, 3],
            ),
            ("a limit of zero", of_kind_k(Some(0)), &[]),
        ] {
            let entries = log.query(filter).await.unwrap();
            let got: Vec<u64> = entries.iter().map(|e| e.sequence).collect();
            assert_eq!(got, want, "{at}");
            for entry in entries.iter().filter(|e| e.sequence > 0) {
                assert_eq!(entry.payload, [entry.sequence as u8], "{at}");
            }
        }
    }

    #[tokio::test]
    async fn query_filter_by_actor_user() {
        let (log, store, _tmp) = fresh_log().await;
        let user_uuid = Uuid::new_v4();
        let user = UserId(user_uuid);

        // audit_entries.actor_user FKs to users(id); insert the referenced row.
        sqlx::query(
            "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
             VALUES (?, 'test', 'Test', 'active', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
        )
        .bind(user_uuid.to_string())
        .execute(store.pool())
        .await
        .unwrap();

        let mut event_with_user = sample_event("with.user");
        event_with_user.actor_user = Some(user);

        log.append(sample_event("without.user")).await.unwrap();
        log.append(event_with_user).await.unwrap();

        let entries = log
            .query(AuditQuery {
                actor_user: Some(user),
                ..Default::default()
            })
            .await
            .unwrap();

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].event_kind, "with.user");
    }

    /// The cancellation-safety property `append`'s `begin_with` port relies
    /// on: a `Transaction` dropped uncommitted — the state an append future
    /// cancelled after its `begin_with` returned leaves behind — queues a
    /// ROLLBACK, so the write vanishes and the pooled connection stays usable.
    /// Under the old raw `BEGIN IMMEDIATE` idiom the next borrower of this
    /// 1-connection pool failed with "cannot start a transaction within a
    /// transaction".
    #[tokio::test]
    async fn dropped_uncommitted_transaction_rolls_back_and_frees_the_connection() {
        let (log, _store, tmp) = fresh_log().await;

        // A dedicated 1-connection pool on the same database file: the second
        // transaction below can only run on the connection the dropped one held.
        let opts = sqlx::sqlite::SqliteConnectOptions::new().filename(tmp.path().join("state.db"));
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();

        {
            let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
            sqlx::query(
                "INSERT INTO audit_entries (\
                   id, sequence, timestamp, event_kind, payload, prev_hash, entry_hash\
                 ) VALUES (?, 999, '2026-01-01T00:00:00Z', 'doomed.write', ?, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(Vec::<u8>::new())
            .bind(vec![0u8; 32])
            .bind(vec![0u8; 32])
            .execute(&mut *tx)
            .await
            .unwrap();
            // Dropped here without commit — as a cancelled append would be.
        }

        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM audit_entries WHERE sequence = 999")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(count.0, 0, "the uncommitted write must have rolled back");

        // The real log (its own pool, same file) still appends and chains.
        log.append(sample_event("post.drop")).await.unwrap();
        let v = log.verify_chain(false).await.unwrap();
        assert!(v.valid, "chain must remain valid: {v:?}");
    }

    /// The other place a cancelled append can stop: inside `begin_with`, its
    /// BEGIN run but no `Transaction` returned yet. Were the transaction left
    /// open, it would hold the write lock and every later append would fail.
    ///
    /// This pins the outcome, not what brings it about: with either sqlx's own
    /// rollback or the check of the store's pool broken, it stays green.
    /// `proxenos-store`'s `pool_transaction` tests pin the check, and say why
    /// the probe keeps the write lock through a poll. The steps here are the
    /// same.
    #[tokio::test]
    async fn an_append_dropped_inside_its_begin_leaves_the_log_writable() {
        use sqlx::Connection;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Context, Wake, Waker};
        use std::time::Duration;

        #[derive(Default)]
        struct Wakes(AtomicUsize);
        impl Wake for Wakes {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        impl Wakes {
            fn count(&self) -> usize {
                self.0.load(Ordering::SeqCst)
            }

            /// Wait for a wake after the first `seen`; return the new count.
            async fn past(&self, seen: usize) -> usize {
                tokio::time::timeout(Duration::from_secs(10), async {
                    while self.count() == seen {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                })
                .await
                .expect("the append makes progress");
                self.count()
            }
        }

        let (log, _store, tmp) = fresh_log().await;
        // Outside the pool, and never waits for a lock.
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(tmp.path().join("state.db"))
            .busy_timeout(Duration::ZERO);
        let mut probe = sqlx::SqliteConnection::connect_with(&opts).await.unwrap();

        {
            let wakes = std::sync::Arc::new(Wakes::default());
            let waker = Waker::from(wakes.clone());
            let mut cx = Context::from_waker(&waker);
            let mut append = std::pin::pin!(log.append(sample_event("dropped")));
            let mut seen = 0;
            loop {
                // The BEGIN has run once the probe cannot take the write lock:
                // the append is dropped there. Until then the probe keeps the
                // lock through the poll, so that no poll goes past the BEGIN.
                if let Err(e) = sqlx::query("BEGIN IMMEDIATE").execute(&mut probe).await {
                    assert!(e.to_string().contains("database is locked"), "{e}");
                    break;
                }
                let pending = append.as_mut().poll(&mut cx).is_pending();
                sqlx::query("ROLLBACK").execute(&mut probe).await.unwrap();
                assert!(pending, "the append finished before it could be dropped");
                seen = wakes.past(seen).await;
            }
        }

        log.append(sample_event("after")).await.unwrap();
        let kinds: Vec<String> = log
            .query(AuditQuery::default())
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.event_kind)
            .collect();
        assert_eq!(kinds.last().map(String::as_str), Some("after"));
        assert!(!kinds.iter().any(|k| k == "dropped"), "{kinds:?}");
        let v = log.verify_chain(false).await.unwrap();
        assert!(v.valid, "chain must remain valid: {v:?}");
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 8, ..Default::default() })]

        #[test]
        fn chain_is_always_valid_after_random_appends(
            events in proptest::collection::vec(
                (
                    "[a-z_.]{1,20}",
                    proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
                ),
                0..20,
            )
        ) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();

            rt.block_on(async {
                let (log, _store, _tmp) = fresh_log().await;
                for (kind, payload) in events {
                    log.append(AuditEvent {
                        kind,
                        actor_user: None,
                        actor_session: None,
                        actor_task: None,
                        actor_sandbox: None,
                        payload,
                    }).await.unwrap();
                }
                let v = log.verify_chain(false).await.unwrap();
                assert!(v.valid, "chain must remain valid: {v:?}");
            });
        }
    }
}
