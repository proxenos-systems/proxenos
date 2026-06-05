// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId, WasmModuleId};
use sqlx::Row;
use sqlx::SqlitePool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

/// CRUD layer over the Phase 4 schema. Cloned by the registry
/// composition (4.7) which holds the canonical instance.
#[derive(Debug, Clone)]
pub struct SandboxStore {
    pool: SqlitePool,
}

impl SandboxStore {
    /// Wrap an already-opened pool. The pool comes from
    /// `proxenos_store::Store::open(state_dir).await?.pool().clone()`.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // -------------------------------------------------------------
    // sandboxes
    // -------------------------------------------------------------

    /// Insert a new sandbox row. The `record.sandbox.kind` and
    /// `record.sandbox.terminated_at` are encoded via
    /// [`crate::codec::kind_str`] and the schema's TEXT columns
    /// respectively. Returns
    /// [`SandboxError::Storage`] on a UNIQUE / FK violation.
    pub async fn insert_sandbox(&self, record: &SandboxRecord) -> Result<(), SandboxError> {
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
        .bind(&record.spec_payload)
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
        let sql = if include_terminated {
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes WHERE owner_user = ? \
             ORDER BY created_at"
        } else {
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes WHERE owner_user = ? AND terminated_at IS NULL \
             ORDER BY created_at"
        };
        let rows = sqlx::query(sql)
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
        let rows = sqlx::query(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_linux' AND terminated_at IS NULL \
             ORDER BY created_at",
        )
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
        let rows = sqlx::query(
            "SELECT id, kind, name, owner_user, owning_task, created_by_session, \
                    authorizing_capability, spec_payload, limits_payload, \
                    wasm_module_id, backend_handle, effective_cpu_millicores, \
                    created_at, terminated_at, termination_reason, label, \
                    network_policy_capability_id, network_policy_blob \
             FROM sandboxes \
             WHERE kind = 'native_macos_vm' AND terminated_at IS NULL \
             ORDER BY created_at",
        )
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
        let sql = if include_unloaded {
            "SELECT id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                    imports_summary, exports_summary, loaded_by_session, loaded_at, \
                    unloaded_at \
             FROM wasm_modules WHERE owner_user = ? \
             ORDER BY loaded_at"
        } else {
            "SELECT id, owner_user, name, bytes_hash, bytes_size, features_payload, \
                    imports_summary, exports_summary, loaded_by_session, loaded_at, \
                    unloaded_at \
             FROM wasm_modules WHERE owner_user = ? AND unloaded_at IS NULL \
             ORDER BY loaded_at"
        };
        let rows = sqlx::query(sql)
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

    let sandbox = Sandbox {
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
    let spec_payload: Vec<u8> = row.try_get("spec_payload")?;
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

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, SandboxError> {
    Uuid::parse_str(s).map_err(|_| SandboxError::Backend(format!("malformed UUID in {ctx}: {s}")))
}

fn format_ts(t: OffsetDateTime) -> Result<String, SandboxError> {
    t.format(&Rfc3339)
        .map_err(|_| SandboxError::Backend("timestamp format failed".into()))
}

fn parse_ts(s: &str) -> Result<OffsetDateTime, SandboxError> {
    OffsetDateTime::parse(s, &Rfc3339)
        .map_err(|_| SandboxError::Backend(format!("timestamp parse failed: {s}")))
}
