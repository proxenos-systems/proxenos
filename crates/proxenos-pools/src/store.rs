// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite persistence for the pool registry (v1.0/phase-1 milestone 1.3).
//!
//! `PoolStore` is a thin wrapper around the shared `proxenos_store::Store`
//! pool — it holds no state of its own and is unaware of capabilities and the
//! audit log. [`crate::registry_impl::SqlitePoolRegistry`] composes it with an
//! `Arc<dyn AuditLog>` to add audit emission and actor attribution.
//!
//! **Storage shape.** Each row stores the FULL prost descriptor
//! (`BackendInstanceProto` / `PoolProto`) in `descriptor_blob` — the
//! authoritative value, decoded (and re-validated) on every read. The
//! duplicated columns (`node_id`, `reachability`, `residency`, `enabled`,
//! `serving_variant`, `model_variant_id`) are a denormalized cache used only
//! for `WHERE` / `JOIN` filtering. Every advisory-mirror write
//! decode→mutate→re-encodes the blob AND updates its mirror column inside one
//! `BEGIN IMMEDIATE` transaction so the two never drift.
//!
//! Reads `SELECT descriptor_blob` only (the columns are never the source of
//! truth), so there is no per-table column-list constant or `FromRow` struct —
//! the codec reconstructs the whole value from the blob.

use crate::codec::{decode_backend_instance, decode_pool, encode_backend_instance, encode_pool};
use crate::error::PoolError;
use crate::registry::{PoolFilter, ProbedPool};
use crate::types::{
    BackendInstance, CapabilityClass, Pool, Reachability, Residency, ThroughputSample,
    capability_class_from_str, capability_class_str, reachability_str, residency_str,
};
use proxenos_types::{BackendInstanceId, NodeId, PoolId};
use sqlx::sqlite::SqliteConnection;
use sqlx::{QueryBuilder, Sqlite, SqlitePool, Transaction};
use uuid::Uuid;

/// SQLite-backed persistence for the pool registry. Public to the crate; the
/// `SqlitePoolRegistry` in `registry_impl.rs` owns access (other crates go
/// through the registry).
pub struct PoolStore {
    pool: SqlitePool,
}

impl PoolStore {
    /// Construct a store over `pool`, which must come from
    /// `proxenos_store::Store::open` (so migration `0004` has been applied).
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- reads --------------------------------------------------------------

    /// Fetch a backend instance by id (decoding — and thereby re-validating —
    /// its descriptor blob). `None` if the row does not exist.
    pub async fn get_backend(
        &self,
        id: &BackendInstanceId,
    ) -> Result<Option<BackendInstance>, PoolError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT descriptor_blob FROM backend_instances WHERE id = ?")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(b,)| decode_backend_instance(&b)).transpose()
    }

    /// Fetch a pool by id. `None` if the row does not exist.
    pub async fn get_pool(&self, id: &PoolId) -> Result<Option<Pool>, PoolError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT descriptor_blob FROM pools WHERE id = ?")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(b,)| decode_pool(&b)).transpose()
    }

    /// All backend instances.
    pub async fn list_backends(&self) -> Result<Vec<BackendInstance>, PoolError> {
        let rows: Vec<(Vec<u8>,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT descriptor_blob FROM backend_instances ORDER BY {}",
            proxenos_store::time_sort_key("created_at")
        )))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(b,)| decode_backend_instance(&b))
            .collect()
    }

    /// All pools. `include_disabled = false` excludes operator-disabled pools.
    pub async fn list_pools(&self, include_disabled: bool) -> Result<Vec<Pool>, PoolError> {
        let by_time = proxenos_store::time_sort_key("created_at");
        let sql = if include_disabled {
            format!("SELECT descriptor_blob FROM pools ORDER BY {by_time}")
        } else {
            format!("SELECT descriptor_blob FROM pools WHERE enabled = 1 ORDER BY {by_time}")
        };
        let rows: Vec<(Vec<u8>,)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(|(b,)| decode_pool(&b)).collect()
    }

    /// Routable pools: enabled, on a reachable backend. Deliberately does NOT
    /// filter on residency — a `paged_out` pool is still routable (at a load
    /// cost the router weights); the registry never hides it. Optional
    /// model/node narrowing.
    pub async fn list_routable_pools(&self, filter: &PoolFilter) -> Result<Vec<Pool>, PoolError> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT p.descriptor_blob FROM pools p \
             JOIN backend_instances b ON p.backend_instance_id = b.id \
             WHERE p.enabled = 1 AND b.reachability = 'reachable'",
        );
        if let Some(m) = &filter.model_variant_id {
            qb.push(" AND p.model_variant_id = ").push_bind(m.clone());
        }
        if let Some(n) = &filter.node {
            qb.push(" AND p.node_id = ")
                .push_bind(n.as_str().to_string());
        }
        qb.push(" ORDER BY ")
            .push(proxenos_store::time_sort_key("p.created_at"));
        let rows: Vec<(Vec<u8>,)> = qb.build_query_as().fetch_all(&self.pool).await?;
        rows.into_iter().map(|(b,)| decode_pool(&b)).collect()
    }

    // ---- backend writes -----------------------------------------------------

    /// Persist a freshly-assembled backend instance (the caller generates the
    /// id and sets `reachability` / `last_probed_at`).
    ///
    /// The `endpoint_url` is URL-parsed and normalized here (so the stored
    /// blob, and every later read, sees the canonical form), and a duplicate
    /// `(node, endpoint_url)` on the same node is rejected with
    /// [`PoolError::Conflict`] — the registry's natural key. The
    /// select-then-insert runs in one `BEGIN IMMEDIATE` transaction so two
    /// concurrent registers can't both pass the scan.
    pub async fn insert_backend(&self, b: &BackendInstance) -> Result<(), PoolError> {
        let normalized_url = normalize_endpoint_url(&b.endpoint_url)?;
        // Store the normalized URL so the blob matches the key we dedup on.
        let mut to_store = b.clone();
        to_store.endpoint_url = normalized_url.clone();
        let blob = encode_backend_instance(&to_store)?;
        let now = now_ts()?;

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            // Reject a duplicate (node, endpoint_url): scan this node's existing
            // backends (a handful at v1 scale), decode, compare normalized URLs.
            let existing: Vec<(Vec<u8>,)> =
                sqlx::query_as("SELECT descriptor_blob FROM backend_instances WHERE node_id = ?")
                    .bind(to_store.node.as_str())
                    .fetch_all(&mut *tx)
                    .await?;
            for (eb,) in &existing {
                if decode_backend_instance(eb)?.endpoint_url == normalized_url {
                    return Err(PoolError::Conflict(
                        "backend already registered for this endpoint on this node",
                    ));
                }
            }
            sqlx::query(
                "INSERT INTO backend_instances \
                    (id, node_id, reachability, descriptor_blob, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(to_store.id.0.to_string())
            .bind(to_store.node.as_str())
            .bind(reachability_str(to_store.reachability))
            .bind(&blob)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_unique(e, "backend id"))?;
            Ok(())
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Remove a backend instance, cascading its pools (FK `ON DELETE CASCADE`).
    /// Returns the number of pools removed for the `backend.removed` audit
    /// payload. `NotFound` if the backend does not exist.
    pub async fn remove_backend(&self, id: &BackendInstanceId) -> Result<u32, PoolError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            let exists: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM backend_instances WHERE id = ?")
                    .bind(id.0.to_string())
                    .fetch_optional(&mut *tx)
                    .await?;
            if exists.is_none() {
                return Err(PoolError::NotFound("backend"));
            }
            let (count,): (i64,) =
                sqlx::query_as("SELECT COUNT(*) FROM pools WHERE backend_instance_id = ?")
                    .bind(id.0.to_string())
                    .fetch_one(&mut *tx)
                    .await?;
            sqlx::query("DELETE FROM backend_instances WHERE id = ?")
                .bind(id.0.to_string())
                .execute(&mut *tx)
                .await?;
            Ok(u32::try_from(count).unwrap_or(u32::MAX))
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Record a backend probe's observations in one transaction: set
    /// `reachability` (returning `Some(old)` only on an actual transition, so the
    /// registry emits `backend.reachability_changed` only then), overwrite
    /// `backend_version` / `memory_ceiling_bytes` when the probe supplied them
    /// (`None` leaves the stored value — an unreachable probe must not clobber the
    /// last-known facts), and stamp `last_probed_at = now()`. Unlike a pure
    /// reachability set this ALWAYS writes — the probe timestamp advances every
    /// pass. `NotFound` if the backend is gone.
    pub async fn record_backend_probe(
        &self,
        id: &BackendInstanceId,
        reachable: bool,
        backend_version: Option<String>,
        observed_ceiling: Option<u64>,
    ) -> Result<Option<Reachability>, PoolError> {
        let r = if reachable {
            Reachability::Reachable
        } else {
            Reachability::Unreachable
        };
        let now = now_ts()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            let row: Option<(Vec<u8>,)> =
                sqlx::query_as("SELECT descriptor_blob FROM backend_instances WHERE id = ?")
                    .bind(id.0.to_string())
                    .fetch_optional(&mut *tx)
                    .await?;
            let (blob,) = row.ok_or(PoolError::NotFound("backend"))?;
            let mut backend = decode_backend_instance(&blob)?;
            let old = backend.reachability;
            backend.reachability = r;
            // Overwrite version / ceiling only when the probe supplied them.
            if let Some(v) = backend_version {
                backend.backend_version = Some(v);
            }
            if let Some(c) = observed_ceiling {
                backend.memory_ceiling_bytes = Some(c);
            }
            backend.last_probed_at = Some(now.clone());
            let new_blob = encode_backend_instance(&backend)?;
            sqlx::query(
                "UPDATE backend_instances \
                 SET descriptor_blob = ?, reachability = ?, updated_at = ? WHERE id = ?",
            )
            .bind(new_blob)
            .bind(reachability_str(r))
            .bind(&now)
            .bind(id.0.to_string())
            .execute(&mut *tx)
            .await?;
            Ok(if old == r { None } else { Some(old) })
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    // ---- pool writes --------------------------------------------------------

    /// Upsert a probe result. Looks up `(backend, model, serving_variant)`; on
    /// first sight generates the `PoolId`, sets `enabled = true`, and returns
    /// `(id, true)` so the registry emits `pool.discovered`. On a repeat sight
    /// it refreshes only the probe-derived fields, **preserving** the operator
    /// `enabled` flag, and returns `(id, false)`. `NotFound("backend")` if the
    /// probed backend does not exist.
    pub async fn upsert_pool_from_probe(
        &self,
        probed: &ProbedPool,
    ) -> Result<(PoolId, bool), PoolError> {
        let serving = probed.serving_variant.as_deref().unwrap_or("");
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            // The backend's node (also the existence check — a probe can't
            // describe a pool on a backend we don't know).
            let node_row: Option<(String,)> =
                sqlx::query_as("SELECT node_id FROM backend_instances WHERE id = ?")
                    .bind(probed.backend_instance.0.to_string())
                    .fetch_optional(&mut *tx)
                    .await?;
            let (node_str,) = node_row.ok_or(PoolError::NotFound("backend"))?;
            let node = NodeId::new(node_str)
                .map_err(|_| PoolError::InvalidEncoding("stored node_id is empty"))?;

            let existing: Option<(String, Vec<u8>)> = sqlx::query_as(
                "SELECT id, descriptor_blob FROM pools \
                 WHERE backend_instance_id = ? AND model_variant_id = ? AND serving_variant = ?",
            )
            .bind(probed.backend_instance.0.to_string())
            .bind(&probed.model_variant_id)
            .bind(serving)
            .fetch_optional(&mut *tx)
            .await?;

            let now = now_ts()?;
            match existing {
                Some((id_str, blob)) => {
                    let prev = decode_pool(&blob)?;
                    // Preserve id + the operator `enabled` flag; refresh the
                    // probe-derived fields and stamp a fresh `last_probed_at`
                    // (the registry owns the probe timestamp).
                    //
                    // `effective_throughput`: a probe that carries no sample
                    // keeps the stored one — the probe never benches, so on
                    // every reconcile pass `probed` is `None` here and the
                    // operator's calibration (`record_pool_throughput`,
                    // throughput's only writer) must survive it. A probe that
                    // DOES carry a sample (a backend exposing its own prior
                    // bench) updates it. Live-found at v1.0/8.4: without the
                    // `.or`, every pass silently wiped every calibration.
                    let pool = Pool {
                        id: prev.id,
                        backend_instance: probed.backend_instance,
                        node,
                        model_variant_id: probed.model_variant_id.clone(),
                        serving_variant: probed.serving_variant.clone(),
                        model_facts: probed.model_facts.clone(),
                        acceleration: probed.acceleration.clone(),
                        cost_vector: probed.cost_vector,
                        residency: probed.residency,
                        effective_throughput: probed
                            .effective_throughput
                            .or(prev.effective_throughput),
                        enabled: prev.enabled,
                        last_probed_at: Some(now.clone()),
                    };
                    let new_blob = encode_pool(&pool)?;
                    sqlx::query(
                        "UPDATE pools \
                         SET node_id = ?, descriptor_blob = ?, residency = ?, updated_at = ? \
                         WHERE id = ?",
                    )
                    .bind(pool.node.as_str())
                    .bind(new_blob)
                    .bind(residency_str(pool.residency))
                    .bind(&now)
                    .bind(&id_str)
                    .execute(&mut *tx)
                    .await?;
                    Ok((
                        PoolId(parse_uuid(&id_str, "stored pool id is not a UUID")?),
                        false,
                    ))
                }
                None => {
                    let pid = PoolId(Uuid::new_v4());
                    // The registry stamps `last_probed_at` (the settled phase-2
                    // decision — oMLX supplies no probe timestamp, and stamping
                    // here is forgetting-proof for every future adapter).
                    let pool = Pool {
                        id: pid,
                        backend_instance: probed.backend_instance,
                        node,
                        model_variant_id: probed.model_variant_id.clone(),
                        serving_variant: probed.serving_variant.clone(),
                        model_facts: probed.model_facts.clone(),
                        acceleration: probed.acceleration.clone(),
                        cost_vector: probed.cost_vector,
                        residency: probed.residency,
                        effective_throughput: probed.effective_throughput,
                        enabled: true,
                        last_probed_at: Some(now.clone()),
                    };
                    let blob = encode_pool(&pool)?;
                    sqlx::query(
                        "INSERT INTO pools \
                            (id, backend_instance_id, node_id, model_variant_id, \
                             serving_variant, residency, enabled, descriptor_blob, \
                             created_at, updated_at) \
                         VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?, ?)",
                    )
                    .bind(pid.0.to_string())
                    .bind(probed.backend_instance.0.to_string())
                    .bind(pool.node.as_str())
                    .bind(&probed.model_variant_id)
                    .bind(serving)
                    .bind(residency_str(pool.residency))
                    .bind(blob)
                    .bind(&now)
                    .bind(&now)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| map_unique(e, "pool (backend, model, serving_variant)"))?;
                    Ok((pid, true))
                }
            }
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Set a pool's advisory residency (blob + mirror column) and stamp
    /// `last_probed_at = now()`. No audit (advisory state).
    pub async fn set_pool_residency(&self, id: &PoolId, r: Residency) -> Result<(), PoolError> {
        let now = now_ts()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            let mut pool = decode_pool(&pool_blob(&mut tx, id).await?)?;
            pool.residency = r;
            pool.last_probed_at = Some(now.clone());
            let new_blob = encode_pool(&pool)?;
            sqlx::query(
                "UPDATE pools SET descriptor_blob = ?, residency = ?, updated_at = ? WHERE id = ?",
            )
            .bind(new_blob)
            .bind(residency_str(r))
            .bind(&now)
            .bind(id.0.to_string())
            .execute(&mut *tx)
            .await?;
            Ok(())
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Record a pool's latest effective-throughput sample (blob only — there is
    /// no throughput mirror column) and stamp `last_probed_at = now()`. No audit
    /// (advisory state).
    ///
    /// This is throughput's ONLY writer, and the sample arrives from an adapter
    /// verbatim (`calibrate_pool`, tag 86) — a JSON `gen_tps` above `f32::MAX`
    /// deserializes to `+Inf` under serde's `as` cast. The refusal is
    /// [`encode_pool`]'s [`crate::Pool::validate`] call, which is why there is
    /// no separate guard here: the write cannot land a sample that is not a
    /// measurement, and the last good calibration survives the failed
    /// transaction (M5/R11).
    pub async fn record_pool_throughput(
        &self,
        id: &PoolId,
        sample: ThroughputSample,
    ) -> Result<(), PoolError> {
        let now = now_ts()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            let mut pool = decode_pool(&pool_blob(&mut tx, id).await?)?;
            pool.effective_throughput = Some(sample);
            pool.last_probed_at = Some(now.clone());
            let new_blob = encode_pool(&pool)?;
            sqlx::query("UPDATE pools SET descriptor_blob = ?, updated_at = ? WHERE id = ?")
                .bind(new_blob)
                .bind(&now)
                .bind(id.0.to_string())
                .execute(&mut *tx)
                .await?;
            Ok(())
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Set a pool's operator `enabled` flag (blob + mirror column).
    pub async fn set_pool_enablement(&self, id: &PoolId, enabled: bool) -> Result<(), PoolError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let result = async {
            let mut pool = decode_pool(&pool_blob(&mut tx, id).await?)?;
            pool.enabled = enabled;
            let new_blob = encode_pool(&pool)?;
            sqlx::query(
                "UPDATE pools SET descriptor_blob = ?, enabled = ?, updated_at = ? WHERE id = ?",
            )
            .bind(new_blob)
            .bind(i64::from(enabled))
            .bind(now_ts()?)
            .bind(id.0.to_string())
            .execute(&mut *tx)
            .await?;
            Ok(())
        }
        .await;
        finish_txn(tx, result.is_ok()).await?;
        result
    }

    /// Remove a pool. `NotFound` if it does not exist.
    pub async fn remove_pool(&self, id: &PoolId) -> Result<(), PoolError> {
        let res = sqlx::query("DELETE FROM pools WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            Err(PoolError::NotFound("pool"))
        } else {
            Ok(())
        }
    }

    // ---- class overrides ----------------------------------------------------

    /// The capability-class override for a model, if any.
    pub async fn get_class_override(
        &self,
        model_variant_id: &str,
    ) -> Result<Option<CapabilityClass>, PoolError> {
        let row: Option<(String,)> = sqlx::query_as(
            "SELECT capability_class FROM model_class_overrides WHERE model_variant_id = ?",
        )
        .bind(model_variant_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(s,)| capability_class_from_str(&s)).transpose()
    }

    /// Set (`Some`) or clear (`None`) a model's capability-class override.
    /// `set_by_session` is left NULL in v1.3 (the audit event carries the
    /// actor; see the `0004` migration).
    pub async fn set_class_override(
        &self,
        model_variant_id: &str,
        class: Option<CapabilityClass>,
    ) -> Result<(), PoolError> {
        match class {
            Some(c) => {
                let now = now_ts()?;
                sqlx::query(
                    "INSERT INTO model_class_overrides \
                        (model_variant_id, capability_class, set_by_session, created_at, updated_at) \
                     VALUES (?, ?, NULL, ?, ?) \
                     ON CONFLICT(model_variant_id) DO UPDATE \
                       SET capability_class = excluded.capability_class, \
                           updated_at = excluded.updated_at",
                )
                .bind(model_variant_id)
                .bind(capability_class_str(c))
                .bind(&now)
                .bind(&now)
                .execute(&self.pool)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM model_class_overrides WHERE model_variant_id = ?")
                    .bind(model_variant_id)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }
}

// =============================================================================
// Small helpers
// =============================================================================

/// `SELECT` a pool's descriptor blob inside a transaction, mapping a missing
/// row to [`PoolError::NotFound`].
async fn pool_blob(conn: &mut SqliteConnection, id: &PoolId) -> Result<Vec<u8>, PoolError> {
    let row: Option<(Vec<u8>,)> = sqlx::query_as("SELECT descriptor_blob FROM pools WHERE id = ?")
        .bind(id.0.to_string())
        .fetch_optional(&mut *conn)
        .await?;
    row.map(|(b,)| b).ok_or(PoolError::NotFound("pool"))
}

/// `COMMIT` on success, best-effort `ROLLBACK` otherwise (the `CapabilityStore`
/// pattern). A `COMMIT` failure surfaces as the method's error. Consumes the
/// [`Transaction`] guard either way; if the caller is cancelled before reaching
/// here, the guard's `Drop` queues the `ROLLBACK` — the reason these methods
/// hold a `Transaction` instead of issuing raw `BEGIN`/`COMMIT` on a pooled
/// connection (which a mid-body drop would return to the pool still open).
async fn finish_txn(tx: Transaction<'static, Sqlite>, committed: bool) -> Result<(), PoolError> {
    if committed {
        tx.commit().await?;
    } else {
        let _ = tx.rollback().await;
    }
    Ok(())
}

/// Map a SQLite `UNIQUE`-constraint violation to a typed [`PoolError::Conflict`];
/// any other database error stays a [`PoolError::Storage`].
fn map_unique(e: sqlx::Error, ctx: &'static str) -> PoolError {
    if proxenos_store::is_unique_violation(&e) {
        PoolError::Conflict(ctx)
    } else {
        PoolError::Storage(e)
    }
}

/// The current instant as an RFC 3339 `Z` string (the `created_at` / `updated_at`
/// bookkeeping columns; the audit hash commits to its own timestamp separately).
fn now_ts() -> Result<String, PoolError> {
    proxenos_store::now_rfc3339().map_err(|_| PoolError::InvalidEncoding("timestamp format failed"))
}

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, PoolError> {
    Uuid::parse_str(s).map_err(|_| PoolError::InvalidEncoding(ctx))
}

/// Parse and normalize an operator-supplied endpoint URL into its canonical
/// serialization (the `(node, endpoint_url)` dedup key). Requires an
/// `http`/`https` scheme and a host; rejects anything else with
/// [`PoolError::InvalidDescriptor`]. The `url` crate lowercases the host and
/// drops a scheme-default port, so `HTTP://Host:80/v1` and `http://host/v1`
/// normalize equal and collide.
fn normalize_endpoint_url(raw: &str) -> Result<String, PoolError> {
    let parsed = url::Url::parse(raw.trim())
        .map_err(|_| PoolError::InvalidDescriptor("endpoint_url is not a valid URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(PoolError::InvalidDescriptor(
            "endpoint_url must be an http or https URL",
        ));
    }
    if parsed.host_str().is_none() {
        return Err(PoolError::InvalidDescriptor("endpoint_url has no host"));
    }
    Ok(parsed.to_string())
}
