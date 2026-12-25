// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxStore`]: SQLite CRUD for the `sandboxes` and
//! `wasm_modules` tables introduced in migration 0002.
//!
//! Mirrors the shape of `proxenos_credentials::CredentialStore` and
//! `proxenos_capabilities::CapabilityStore`: owns a [`SqlitePool`]
//! by value, no `Arc`, no internal `Mutex` (sqlx serializes writes
//! at the connection-pool level, and the schema's `UNIQUE`
//! constraints catch logical races).
//!
//! Audit emission for store-layer writes is **not** done here.
//! Audit fires at the registry/supervisor layer (milestone 4.7+)
//! where the full context (authorizing capability, calling
//! session) is available without round-tripping through the row.
//!
//! Per CLAUDE.md tooling notes, queries use the runtime
//! `sqlx::query` API. The compile-time `query!` macro is
//! deliberately avoided since the workspace builds without a live
//! `DATABASE_URL`.

use crate::codec::{kind_from_str, kind_str, termination_reason_from_str, termination_reason_str};
use crate::error::SandboxError;
use crate::record::{SandboxRecord, WasmModuleRecord};
use crate::sandbox::{Sandbox, TerminationReason};
use prost::Message;
use proxenos_proto::sandbox::{SandboxSpecProto, env_value_proto::Value};
use proxenos_store::time_sort_key;
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId, WasmModuleId};
use sqlx::Row;
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

/// CRUD layer over the Phase 4 schema. Cloned by the registry
/// composition (4.7) which holds the canonical instance.
#[derive(Debug, Clone)]
pub struct SandboxStore {
    pool: SqlitePool,
}

/// One `network_connections` row, decoded for the
/// [`list_recent_network_events`](SandboxStore::list_recent_network_events)
/// RPC (v1.0/3.8). The hash-chained audit log is the canonical record of
/// each egress decision; this is the queryable mirror. Field order
/// mirrors the table columns.
#[derive(Debug, Clone)]
pub struct NetworkConnectionRow {
    /// The connection's `event_id` (UUIDv4), correlating this row with
    /// its `network.connection_*` audit entries. Primary key.
    pub event_id: String,
    /// The originating sandbox.
    pub sandbox_id: SandboxId,
    /// The recipe the sandbox was launched from, if any (always `None`
    /// in v1.0 — recipes land in phase-4).
    pub recipe_id: Option<String>,
    /// Destination host from the `CONNECT` line.
    pub destination_host: String,
    /// Destination port.
    pub destination_port: u16,
    /// The connection's label — the admitting DECLARED protocol, or the
    /// scheme-default macro for a refused target (ADR 0037):
    /// `"https" | "http" | "ssh" | "tcp"`, `Protocol::as_str`.
    pub protocol: String,
    /// `"allowed"` or `"denied"`.
    pub decision: String,
    /// The denial reason (an append-only `NETWORK_DENIAL_REASONS`
    /// string) for denied rows; `None` for allowed rows.
    pub reason: Option<String>,
    /// Bytes the sandbox sent upstream (0 until close).
    pub bytes_uploaded: u64,
    /// Bytes returned to the sandbox (0 until close).
    pub bytes_downloaded: u64,
    /// When the decision was recorded (RFC 3339 with `Z`).
    pub started_at: String,
    /// When the connection closed (RFC 3339 with `Z`); `None` while the
    /// connection is in-flight, and for denied rows (which never open).
    pub ended_at: Option<String>,
}

/// An encoded spec without its literal environment variables, neither name nor
/// value: a value is the user's own text and may be a secret, and nothing reads
/// either back from a row. A credential entry stays: it names a handle.
fn without_literals(spec_payload: &[u8]) -> Result<Vec<u8>, SandboxError> {
    let mut spec = SandboxSpecProto::decode(spec_payload)
        .map_err(|e| SandboxError::Backend(format!("decode SandboxSpec: {e}")))?;
    spec.env.retain(|entry| {
        let value = entry.value.as_ref().and_then(|v| v.value.as_ref());
        matches!(value, Some(Value::Credential(_)))
    });
    if let Some(features) = &mut spec.wasi_features {
        features.env_vars.clear();
    }
    Ok(spec.encode_to_vec())
}

impl SandboxStore {
    /// Wrap an already-opened pool. The pool comes from
    /// `proxenos_store::Store::open(state_dir).await?.pool().clone()`.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The pool, for the hermetic tests that inject a store fault (a SQLite
    /// trigger) under a close (future/0238).
    #[cfg(test)]
    pub(crate) fn pool_for_test(&self) -> &SqlitePool {
        &self.pool
    }

    // -------------------------------------------------------------
    // sandboxes
    // -------------------------------------------------------------

    /// Insert a new sandbox row. The `record.sandbox.kind` and
    /// `record.sandbox.terminated_at` are encoded via
    /// [`crate::codec::kind_str`] and the schema's TEXT columns
    /// respectively. The row gets the spec without its literal environment
    /// variables. Returns
    /// [`SandboxError::Storage`] on a UNIQUE / FK violation.
    pub async fn insert_sandbox(&self, record: &SandboxRecord) -> Result<(), SandboxError> {
        let spec_payload = without_literals(&record.spec_payload)?;
        sqlx::query(
            "INSERT INTO sandboxes (\
                id, kind, name, owner_user, owning_task, created_by_session, \
                authorizing_capability, spec_payload, limits_payload, \
                wasm_module_id, backend_handle, effective_cpu_millicores, \
                created_at, terminated_at, termination_reason, label, \
                network_policy_capability_id, network_policy_blob) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(record.sandbox.id.0.to_string())
        .bind(kind_str(record.sandbox.kind))
        .bind(&record.sandbox.name)
        .bind(record.sandbox.owner_user.0.to_string())
        .bind(record.sandbox.owning_task.map(|t| t.0.to_string()))
        .bind(record.sandbox.created_by_session.0.to_string())
        .bind(record.sandbox.authorizing_capability.0.to_string())
        .bind(spec_payload)
        .bind(&record.limits_payload)
        .bind(record.wasm_module_id.map(|m| m.0.to_string()))
        .bind(record.backend_handle.clone())
        .bind(record.effective_cpu_millicores as i64)
        .bind(format_ts(record.sandbox.created_at)?)
        .bind(record.sandbox.terminated_at.map(format_ts).transpose()?)
        .bind(
            record
                .sandbox
                .termination_reason
                .as_ref()
                .map(termination_reason_str),
        )
        .bind(&record.label)
        .bind(record.network_policy_capability_id.map(|c| c.0.to_string()))
        .bind(record.network_policy_blob.clone())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch one sandbox by id. Returns `Ok(None)` for unknown ids.
    pub async fn get_sandbox(&self, id: SandboxId) -> Result<Option<SandboxRecord>, SandboxError> {
        let row = sqlx::query(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes WHERE id = ?",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(row_to_sandbox_record).transpose()
    }

    /// Enumerate sandboxes owned by `owner`. With
    /// `include_terminated = false`, the `idx_sandboxes_active`
    /// partial index is exercised.
    pub async fn list_sandboxes(
        &self,
        owner: UserId,
        include_terminated: bool,
    ) -> Result<Vec<SandboxRecord>, SandboxError> {
        let by_time = time_sort_key("created_at");
        let sql = if include_terminated {
            format!(
                "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes WHERE owner_user = ? \
             ORDER BY {by_time}"
            )
        } else {
            format!(
                "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes WHERE owner_user = ? AND terminated_at IS NULL \
             ORDER BY {by_time}"
            )
        };
        let rows = sqlx::query(&sql)
            .bind(owner.0.to_string())
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(row_to_sandbox_record).collect()
    }

    /// All native-Linux sandboxes with `terminated_at IS NULL`,
    /// across all owners. Used by
    /// `crate::backend::native_linux::NativeLinuxBackend::reconcile_at_startup`
    /// (4.4d) to find orphan candidates after a daemon restart.
    /// (Plain text — `native_linux` is `cfg(target_os = "linux")`
    /// and out of scope when documenting on darwin hosts.)
    /// The returned rows may include sandboxes whose init PID is
    /// still alive (the caller distinguishes via `/proc/<pid>`
    /// liveness check).
    pub async fn list_active_native(&self) -> Result<Vec<SandboxRecord>, SandboxError> {
        let rows = sqlx::query(&format!(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_linux' AND terminated_at IS NULL \
             ORDER BY {}",
            time_sort_key("created_at")
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(row_to_sandbox_record).collect()
    }

    /// Linux micro-VM analog of [`Self::list_active_native`]
    /// (byzantion/8.1). Used by the Firecracker backend's
    /// `reconcile_at_startup` (Linux-only; not an intra-doc link — the
    /// backend is `cfg`-gated off elsewhere) to enumerate
    /// `terminated_at IS NULL` rows surviving a previous daemon
    /// process. Unlike the AVF/HCS rows these may name a VMM process
    /// that is STILL ALIVE — the caller identity-checks the
    /// `fc_<pid>_<starttime>` handle and kills the group before
    /// orphaning (ledger 8).
    pub async fn list_active_native_linux_vm(&self) -> Result<Vec<SandboxRecord>, SandboxError> {
        let rows = sqlx::query(&format!(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_linux_vm' AND terminated_at IS NULL \
             ORDER BY {}",
            time_sort_key("created_at")
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(row_to_sandbox_record).collect()
    }

    /// Native-macOS analog of [`Self::list_active_native`]. Used by
    /// `NativeMacOsVmBackend::reconcile_at_startup` (macOS-only; not an
    /// intra-doc link because that backend is `cfg`-gated off on Linux)
    /// to enumerate any `terminated_at IS NULL` rows surviving from a
    /// previous daemon process. AVF VMs don't survive daemon
    /// restart, so every row this query returns is, by definition,
    /// an orphan that reconcile will mark `Orphaned`.
    pub async fn list_active_native_macos(&self) -> Result<Vec<SandboxRecord>, SandboxError> {
        let rows = sqlx::query(&format!(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_macos_vm' AND terminated_at IS NULL \
             ORDER BY {}",
            time_sort_key("created_at")
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(row_to_sandbox_record).collect()
    }

    /// Native-Windows analog of [`Self::list_active_native_macos`]. Used by
    /// `NativeWindowsVmBackend::reconcile_at_startup` (Windows-only; not an
    /// intra-doc link because that backend is `cfg`-gated off elsewhere) to
    /// enumerate any `terminated_at IS NULL` rows surviving from a previous daemon
    /// process. HCS compute systems are owned by the privileged helper and may
    /// survive a daemon-process exit, so reconcile must shut each identifiable
    /// UVM down before marking any row `Orphaned`. Cross-platform query (no
    /// `cfg`): only the Windows backend calls it, exactly as the macOS query is
    /// macOS-only by its sole caller.
    pub async fn list_active_native_windows(&self) -> Result<Vec<SandboxRecord>, SandboxError> {
        let rows = sqlx::query(&format!(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_windows_vm' AND terminated_at IS NULL \
             ORDER BY {}",
            time_sort_key("created_at")
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(row_to_sandbox_record).collect()
    }

    /// Mark a sandbox terminated. Idempotent on rows that are
    /// already terminated (the UPDATE leaves the existing
    /// `terminated_at` and `termination_reason` in place via the
    /// `WHERE terminated_at IS NULL` filter; mirroring
    /// `mark_credential_revoked`).
    pub async fn mark_sandbox_terminated(
        &self,
        id: SandboxId,
        when: OffsetDateTime,
        reason: TerminationReason,
    ) -> Result<(), SandboxError> {
        sqlx::query(
            "UPDATE sandboxes \
             SET terminated_at = ?, termination_reason = ? \
             WHERE id = ? AND terminated_at IS NULL",
        )
        .bind(format_ts(when)?)
        .bind(termination_reason_str(&reason))
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // -------------------------------------------------------------
    // wasm_modules
    // -------------------------------------------------------------

    /// Insert a new wasm-module row. Re-inserting under the same
    /// `(owner_user, name)` returns
    /// [`SandboxError::Storage`] (UNIQUE violation); callers
    /// must unload before re-loading.
    pub async fn insert_module(&self, record: &WasmModuleRecord) -> Result<(), SandboxError> {
        sqlx::query(
            "INSERT INTO wasm_modules (\
                id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                imports_summary, exports_summary, loaded_by_session, loaded_at, \
                unloaded_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(record.id.0.to_string())
        .bind(record.owner_user.0.to_string())
        .bind(&record.name)
        .bind(record.bytes_hash.to_vec())
        .bind(record.bytes_size as i64)
        .bind(&record.features_payload)
        .bind(&record.imports_summary)
        .bind(&record.exports_summary)
        .bind(record.loaded_by_session.0.to_string())
        .bind(format_ts(record.loaded_at)?)
        .bind(record.unloaded_at.map(format_ts).transpose()?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch one wasm module by id.
    pub async fn get_module(
        &self,
        id: WasmModuleId,
    ) -> Result<Option<WasmModuleRecord>, SandboxError> {
        let row = sqlx::query(
            "SELECT id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                    imports_summary, exports_summary, loaded_by_session, loaded_at, \
                    unloaded_at \
             FROM wasm_modules WHERE id = ?",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(row_to_module_record).transpose()
    }

    /// Enumerate modules for `owner`. With `include_unloaded =
    /// false` returns only modules currently loaded.
    pub async fn list_modules(
        &self,
        owner: UserId,
        include_unloaded: bool,
    ) -> Result<Vec<WasmModuleRecord>, SandboxError> {
        let by_time = time_sort_key("loaded_at");
        let sql = if include_unloaded {
            format!(
                "SELECT id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                    imports_summary, exports_summary, loaded_by_session, loaded_at, \
                    unloaded_at \
             FROM wasm_modules WHERE owner_user = ? \
             ORDER BY {by_time}"
            )
        } else {
            format!(
                "SELECT id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                    imports_summary, exports_summary, loaded_by_session, loaded_at, \
                    unloaded_at \
             FROM wasm_modules WHERE owner_user = ? AND unloaded_at IS NULL \
             ORDER BY {by_time}"
            )
        };
        let rows = sqlx::query(&sql)
            .bind(owner.0.to_string())
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(row_to_module_record).collect()
    }

    /// Mark a module unloaded. Idempotent: re-marking after the
    /// fact leaves the original `unloaded_at` in place via the
    /// `WHERE unloaded_at IS NULL` filter.
    pub async fn mark_module_unloaded(
        &self,
        id: WasmModuleId,
        when: OffsetDateTime,
    ) -> Result<(), SandboxError> {
        sqlx::query(
            "UPDATE wasm_modules \
             SET unloaded_at = ? \
             WHERE id = ? AND unloaded_at IS NULL",
        )
        .bind(format_ts(when)?)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // -------------------------------------------------------------
    // network_connections (v1.0/3.8)
    // -------------------------------------------------------------

    /// Record an egress decision (`decision` = `"allowed"` |
    /// `"denied"`) at the moment the proxy makes it. `reason` is the
    /// append-only denial reason for denials, `None` for allows.
    /// `bytes_*` and `ended_at` stay at their schema defaults (0 / NULL)
    /// until [`finish_network_connection`](Self::finish_network_connection)
    /// stamps them at close — allowed connections only; a denied
    /// connection never opens, so it has no close. The `decision` and
    /// `started_at` columns are `NOT NULL`, so the row is born here at
    /// the decision, not at the bare CONNECT attempt. Returns
    /// [`SandboxError::Storage`] on an FK violation (the `sandboxes` row
    /// must exist — it always does in production, written by create
    /// before any egress connection).
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_network_connection(
        &self,
        event_id: &str,
        sandbox_id: SandboxId,
        recipe_id: Option<&str>,
        destination_host: &str,
        destination_port: u16,
        protocol: &str,
        decision: &str,
        reason: Option<&str>,
        started_at: OffsetDateTime,
    ) -> Result<(), SandboxError> {
        sqlx::query(
            "INSERT INTO network_connections (\
                id, sandbox_id, recipe_id, destination_host, destination_port, \
                protocol, decision, reason, started_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(event_id)
        .bind(sandbox_id.0.to_string())
        .bind(recipe_id)
        .bind(destination_host)
        .bind(i64::from(destination_port))
        .bind(protocol)
        .bind(decision)
        .bind(reason)
        .bind(format_ts(started_at)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Stamp `ended_at` and the final byte counters on an allowed
    /// connection's row at close. The `WHERE ended_at IS NULL` guard makes
    /// a re-close idempotent — the first `ended_at`/bytes stay in place,
    /// mirroring
    /// [`mark_sandbox_terminated`](Self::mark_sandbox_terminated). `finish`
    /// is only ever reached on the allow path (`emit_closed`), never for a
    /// denied `event_id`, so a denied row's still-NULL `ended_at` is never
    /// touched here.
    ///
    /// Byte counters saturate at `i64::MAX` on the `u64 → i64` SQLite bind
    /// (the read side `u64::try_from`s back): a value past `i64::MAX` would
    /// otherwise wrap negative, though `copy_bidirectional` counts make
    /// that exabyte-scale and unreachable.
    pub async fn finish_network_connection(
        &self,
        event_id: &str,
        ended_at: OffsetDateTime,
        bytes_uploaded: u64,
        bytes_downloaded: u64,
    ) -> Result<(), SandboxError> {
        sqlx::query(
            "UPDATE network_connections \
             SET ended_at = ?, bytes_uploaded = ?, bytes_downloaded = ? \
             WHERE id = ? AND ended_at IS NULL",
        )
        .bind(format_ts(ended_at)?)
        .bind(i64::try_from(bytes_uploaded).unwrap_or(i64::MAX))
        .bind(i64::try_from(bytes_downloaded).unwrap_or(i64::MAX))
        .bind(event_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Page over `network_connections` for `owner`, newest-first
    /// (v1.0/3.8). Owner-scoping is enforced by the JOIN to `sandboxes`
    /// on `owner_user` — the connection table has no owner column, it
    /// FKs the sandbox — so a caller never sees another user's events.
    /// `sandbox_filter = Some(id)` restricts to one sandbox; `None`
    /// returns all of the owner's. `after_event_id` pages forward from a
    /// previously-returned row. `limit` caps the page (the dispatch
    /// layer applies the server ceiling before calling).
    ///
    /// Ordering is the composite `(started_at DESC, id DESC)`:
    /// `started_at` is not unique, so the UUID primary key breaks ties
    /// into a total order and the cursor can neither skip nor repeat a
    /// row at a page boundary. `after_event_id` is resolved by a separate
    /// **owner-scoped** lookup first, so an unknown — or another owner's —
    /// `event_id` finds nothing and yields an empty page, never leaking
    /// that row's `started_at` as a boundary.
    pub async fn list_recent_network_events(
        &self,
        owner: UserId,
        sandbox_filter: Option<SandboxId>,
        after_event_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<NetworkConnectionRow>, SandboxError> {
        let owner = owner.0.to_string();
        let sandbox = sandbox_filter.map(|s| s.0.to_string());
        // The order and the cursor's comparison use one key, or a page
        // boundary could skip or repeat a row.
        let by_time = time_sort_key("nc.started_at");
        let rows = match after_event_id {
            // Newest page (no cursor). Bind order: owner, sandbox,
            // sandbox, limit.
            None => {
                sqlx::query(&format!(
                    "SELECT nc.id, nc.sandbox_id, nc.recipe_id, nc.destination_host, \
                            nc.destination_port, nc.protocol, nc.decision, nc.reason, \
                            nc.bytes_uploaded, nc.bytes_downloaded, nc.started_at, nc.ended_at \
                     FROM network_connections nc \
                     JOIN sandboxes s ON s.id = nc.sandbox_id \
                     WHERE s.owner_user = ? \
                       AND (? IS NULL OR nc.sandbox_id = ?) \
                     ORDER BY {by_time} DESC, nc.id DESC \
                     LIMIT ?",
                ))
                .bind(owner.as_str())
                .bind(sandbox.as_deref())
                .bind(sandbox.as_deref())
                .bind(i64::from(limit))
                .fetch_all(&self.pool)
                .await?
            }
            // Page strictly after `after` in (started_at DESC, id DESC).
            // Resolve the cursor's started_at with an owner-scoped lookup
            // first: an unknown or foreign event_id finds nothing and
            // returns an empty page (never another owner's timestamp).
            Some(after) => {
                let cursor = sqlx::query(
                    "SELECT nc.started_at FROM network_connections nc \
                     JOIN sandboxes s ON s.id = nc.sandbox_id \
                     WHERE nc.id = ? AND s.owner_user = ?",
                )
                .bind(after)
                .bind(owner.as_str())
                .fetch_optional(&self.pool)
                .await?;
                let Some(cursor) = cursor else {
                    return Ok(Vec::new());
                };
                let cursor_started_at: String = cursor.try_get("started_at")?;
                // Bind order: owner, sandbox, sandbox, started_at,
                // started_at, after, limit.
                let cursor_time = time_sort_key("?");
                sqlx::query(&format!(
                    "SELECT nc.id, nc.sandbox_id, nc.recipe_id, nc.destination_host, \
                            nc.destination_port, nc.protocol, nc.decision, nc.reason, \
                            nc.bytes_uploaded, nc.bytes_downloaded, nc.started_at, nc.ended_at \
                     FROM network_connections nc \
                     JOIN sandboxes s ON s.id = nc.sandbox_id \
                     WHERE s.owner_user = ? \
                       AND (? IS NULL OR nc.sandbox_id = ?) \
                       AND ( {by_time} < {cursor_time} \
                          OR ( {by_time} = {cursor_time} AND nc.id < ? ) ) \
                     ORDER BY {by_time} DESC, nc.id DESC \
                     LIMIT ?",
                ))
                .bind(owner.as_str())
                .bind(sandbox.as_deref())
                .bind(sandbox.as_deref())
                .bind(&cursor_started_at)
                .bind(&cursor_started_at)
                .bind(after)
                .bind(i64::from(limit))
                .fetch_all(&self.pool)
                .await?
            }
        };
        rows.into_iter()
            .map(row_to_network_connection_row)
            .collect()
    }
}

// =============================================================================
// Row decoders + helpers
// =============================================================================

fn row_to_sandbox_record(row: sqlx::sqlite::SqliteRow) -> Result<SandboxRecord, SandboxError> {
    let id: String = row.try_get("id")?;
    let kind_text: String = row.try_get("kind")?;
    let kind = kind_from_str(&kind_text)
        .ok_or_else(|| SandboxError::Backend(format!("unknown sandboxes.kind: {kind_text}")))?;
    let owning_task: Option<String> = row.try_get("owning_task")?;
    let wasm_module_id: Option<String> = row.try_get("wasm_module_id")?;
    let terminated_at: Option<String> = row.try_get("terminated_at")?;
    let termination_reason_text: Option<String> = row.try_get("termination_reason")?;
    let termination_reason = match termination_reason_text {
        Some(s) => Some(termination_reason_from_str(&s).ok_or_else(|| {
            SandboxError::Backend(format!("unknown sandboxes.termination_reason: {s}"))
        })?),
        None => None,
    };
    // `expects::row::TryGet for u32` is missing in sqlx for the
    // SQLite backend; bind as i64 and narrow.
    let cpu: i64 = row.try_get("effective_cpu_millicores")?;
    let cpu_u32: u32 = u32::try_from(cpu).map_err(|_| {
        SandboxError::Backend(format!("effective_cpu_millicores out of range: {cpu}"))
    })?;

    let spec_payload: Vec<u8> = row.try_get("spec_payload")?;
    let sandbox = Sandbox {
        // The recipe hash lives only inside the spec BLOB (no column, no
        // migration — gortyn/3.2 P3-14). Decode at the proto level, not
        // through `codec::decode_spec`: that path VALIDATES the spec and
        // would turn a row this loader has always been able to read into
        // an error; a legacy row without tag 11 simply reads empty.
        recipe_content_hash: <proxenos_proto::sandbox::SandboxSpecProto as prost::Message>::decode(
            spec_payload.as_slice(),
        )
        .map(|p| p.recipe_content_hash)
        .unwrap_or_default(),
        id: SandboxId(parse_uuid(&id, "sandboxes.id")?),
        kind,
        name: row.try_get("name")?,
        owner_user: UserId(parse_uuid(
            &row.try_get::<String, _>("owner_user")?,
            "sandboxes.owner_user",
        )?),
        owning_task: owning_task
            .map(|s| parse_uuid(&s, "sandboxes.owning_task").map(TaskId))
            .transpose()?,
        created_by_session: SessionId(parse_uuid(
            &row.try_get::<String, _>("created_by_session")?,
            "sandboxes.created_by_session",
        )?),
        authorizing_capability: CapabilityId(parse_uuid(
            &row.try_get::<String, _>("authorizing_capability")?,
            "sandboxes.authorizing_capability",
        )?),
        created_at: parse_ts(&row.try_get::<String, _>("created_at")?)?,
        terminated_at: terminated_at.map(|s| parse_ts(&s)).transpose()?,
        termination_reason,
        // ResourceLimits travel through the spec_payload BLOB; the
        // separately-encoded limits_payload is the cheap
        // query-by-limit path. Re-decode from limits_payload here.
        limits: crate::codec::decode_limits(&row.try_get::<Vec<u8>, _>("limits_payload")?)?,
    };
    let limits_payload: Vec<u8> = row.try_get("limits_payload")?;
    let label: String = row.try_get("label")?;
    let network_policy_capability_id: Option<String> =
        row.try_get("network_policy_capability_id")?;
    let network_policy_blob: Option<Vec<u8>> = row.try_get("network_policy_blob")?;
    Ok(SandboxRecord {
        sandbox,
        spec_payload,
        limits_payload,
        wasm_module_id: wasm_module_id
            .map(|s| parse_uuid(&s, "sandboxes.wasm_module_id").map(WasmModuleId))
            .transpose()?,
        backend_handle: row.try_get("backend_handle")?,
        effective_cpu_millicores: cpu_u32,
        label,
        network_policy_capability_id: network_policy_capability_id
            .map(|s| parse_uuid(&s, "sandboxes.network_policy_capability_id").map(CapabilityId))
            .transpose()?,
        network_policy_blob,
    })
}

fn row_to_module_record(row: sqlx::sqlite::SqliteRow) -> Result<WasmModuleRecord, SandboxError> {
    let id: String = row.try_get("id")?;
    let owner_user: String = row.try_get("owner_user")?;
    let bytes_hash_blob: Vec<u8> = row.try_get("bytes_hash")?;
    let bytes_hash: [u8; 32] = bytes_hash_blob.as_slice().try_into().map_err(|_| {
        SandboxError::Backend(format!(
            "wasm_modules.bytes_hash wrong length: {}",
            bytes_hash_blob.len()
        ))
    })?;
    let bytes_size: i64 = row.try_get("bytes_size")?;
    let bytes_size_u64 = u64::try_from(bytes_size).map_err(|_| {
        SandboxError::Backend(format!("wasm_modules.bytes_size negative: {bytes_size}"))
    })?;
    let loaded_by_session: String = row.try_get("loaded_by_session")?;
    let unloaded_at: Option<String> = row.try_get("unloaded_at")?;
    Ok(WasmModuleRecord {
        id: WasmModuleId(parse_uuid(&id, "wasm_modules.id")?),
        owner_user: UserId(parse_uuid(&owner_user, "wasm_modules.owner_user")?),
        name: row.try_get("name")?,
        bytes_hash,
        bytes_size: bytes_size_u64,
        features_payload: row.try_get("features_payload")?,
        imports_summary: row.try_get("imports_summary")?,
        exports_summary: row.try_get("exports_summary")?,
        loaded_by_session: SessionId(parse_uuid(
            &loaded_by_session,
            "wasm_modules.loaded_by_session",
        )?),
        loaded_at: parse_ts(&row.try_get::<String, _>("loaded_at")?)?,
        unloaded_at: unloaded_at.map(|s| parse_ts(&s)).transpose()?,
    })
}

fn row_to_network_connection_row(
    row: sqlx::sqlite::SqliteRow,
) -> Result<NetworkConnectionRow, SandboxError> {
    // SQLite has no u16/u64 `TryGet`; bind the INTEGER columns as i64
    // and narrow. `started_at`/`ended_at` pass through as the stored
    // RFC3339 TEXT — the RPC echoes them verbatim, no re-parse needed.
    let port: i64 = row.try_get("destination_port")?;
    let destination_port = u16::try_from(port).map_err(|_| {
        SandboxError::Backend(format!(
            "network_connections.destination_port out of range: {port}"
        ))
    })?;
    let uploaded: i64 = row.try_get("bytes_uploaded")?;
    let downloaded: i64 = row.try_get("bytes_downloaded")?;
    Ok(NetworkConnectionRow {
        event_id: row.try_get("id")?,
        sandbox_id: SandboxId(parse_uuid(
            &row.try_get::<String, _>("sandbox_id")?,
            "network_connections.sandbox_id",
        )?),
        recipe_id: row.try_get("recipe_id")?,
        destination_host: row.try_get("destination_host")?,
        destination_port,
        protocol: row.try_get("protocol")?,
        decision: row.try_get("decision")?,
        reason: row.try_get("reason")?,
        bytes_uploaded: u64::try_from(uploaded).map_err(|_| {
            SandboxError::Backend(format!(
                "network_connections.bytes_uploaded negative: {uploaded}"
            ))
        })?,
        bytes_downloaded: u64::try_from(downloaded).map_err(|_| {
            SandboxError::Backend(format!(
                "network_connections.bytes_downloaded negative: {downloaded}"
            ))
        })?,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
    })
}

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, SandboxError> {
    Uuid::parse_str(s).map_err(|_| SandboxError::Backend(format!("malformed UUID in {ctx}: {s}")))
}

fn format_ts(t: OffsetDateTime) -> Result<String, SandboxError> {
    proxenos_store::format_rfc3339(t)
        .map_err(|_| SandboxError::Backend("timestamp format failed".into()))
}

fn parse_ts(s: &str) -> Result<OffsetDateTime, SandboxError> {
    proxenos_store::parse_rfc3339(s)
        .map_err(|_| SandboxError::Backend(format!("timestamp parse failed: {s}")))
}
