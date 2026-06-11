// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! SQLite persistence for the route-alias registry (v1.0/phase-6 milestone
//! 6.1).
//!
//! `RouteAliasStore` is a thin wrapper around the shared `proxenos_store::Store`
//! pool — it holds no state of its own and is unaware of the audit log.
//! [`crate::registry_impl::SqliteRouteAliasRegistry`] composes it with an
//! `Arc<dyn AuditLog>` to add audit emission and actor attribution.
//!
//! **Storage shape.** A route alias is four scalar fields, so each row stores
//! them directly (the `0004 model_class_overrides` small-store pattern, not the
//! `descriptor_blob` pattern). The `target` is split into `target_kind` +
//! `target_value` columns; the policy preset is a nullable discriminant; the
//! hosted opt-in is an `INTEGER` boolean. See migration `0006`.

use crate::error::RoutingError;
use crate::types::{AliasTarget, RouteAlias, policy_preset_from_str, policy_preset_str};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// SQLite-backed persistence for the route-alias registry. Public to the crate;
/// the `SqliteRouteAliasRegistry` in `registry_impl.rs` owns access (other
/// crates go through the registry).
pub struct RouteAliasStore {
    pool: SqlitePool,
}

impl RouteAliasStore {
    /// Construct a store over `pool`, which must come from
    /// `proxenos_store::Store::open` (so migration `0006` has been applied).
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- reads --------------------------------------------------------------

    /// Fetch one alias by name. `None` if no row exists.
    pub async fn get_alias(&self, name: &str) -> Result<Option<RouteAlias>, RoutingError> {
        let row: Option<(String, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT target_kind, target_value, policy, allow_hosted \
             FROM route_aliases WHERE name = ?",
        )
        .bind(name)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(kind, value, policy, allow_hosted)| {
            decode_alias(name.to_string(), kind, value, policy, allow_hosted)
        })
        .transpose()
    }

    /// All aliases, name-ordered (deterministic).
    pub async fn list_aliases(&self) -> Result<Vec<RouteAlias>, RoutingError> {
        let rows: Vec<(String, String, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT name, target_kind, target_value, policy, allow_hosted \
             FROM route_aliases ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(name, kind, value, policy, allow_hosted)| {
                decode_alias(name, kind, value, policy, allow_hosted)
            })
            .collect()
    }

    // ---- writes -------------------------------------------------------------

    /// Create or update an alias (the operator-upsert path).
    pub async fn set_alias(&self, alias: &RouteAlias) -> Result<(), RoutingError> {
        let now = now_ts()?;
        sqlx::query(
            "INSERT INTO route_aliases \
                (name, target_kind, target_value, policy, allow_hosted, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(name) DO UPDATE \
               SET target_kind = excluded.target_kind, \
                   target_value = excluded.target_value, \
                   policy = excluded.policy, \
                   allow_hosted = excluded.allow_hosted, \
                   updated_at = excluded.updated_at",
        )
        .bind(&alias.name)
        .bind(alias.target.kind_str())
        .bind(alias.target.value_str())
        .bind(alias.policy.map(policy_preset_str))
        .bind(alias.allow_hosted)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert an alias only if its name is not already present (the seed path).
    /// Returns `true` if a row was inserted, `false` if the name already
    /// existed — so re-seeding never clobbers an operator's edit.
    pub async fn insert_alias_if_absent(&self, alias: &RouteAlias) -> Result<bool, RoutingError> {
        let now = now_ts()?;
        let result = sqlx::query(
            "INSERT INTO route_aliases \
                (name, target_kind, target_value, policy, allow_hosted, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(name) DO NOTHING",
        )
        .bind(&alias.name)
        .bind(alias.target.kind_str())
        .bind(alias.target.value_str())
        .bind(alias.policy.map(policy_preset_str))
        .bind(alias.allow_hosted)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Remove an alias by name. Returns `true` if a row was deleted.
    pub async fn remove_alias(&self, name: &str) -> Result<bool, RoutingError> {
        let result = sqlx::query("DELETE FROM route_aliases WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }
}

/// Reconstruct a [`RouteAlias`] from its storage columns, decoding the
/// `target` and `policy` discriminants (errors on an unknown value — DB
/// corruption / schema drift).
fn decode_alias(
    name: String,
    target_kind: String,
    target_value: String,
    policy: Option<String>,
    allow_hosted: bool,
) -> Result<RouteAlias, RoutingError> {
    let target = AliasTarget::from_storage(&target_kind, &target_value)?;
    let policy = policy.map(|s| policy_preset_from_str(&s)).transpose()?;
    Ok(RouteAlias {
        name,
        target,
        policy,
        allow_hosted,
    })
}

/// The current instant as an RFC 3339 `Z` string (the `created_at` /
/// `updated_at` bookkeeping columns; the audit hash commits to its own
/// timestamp separately).
fn now_ts() -> Result<String, RoutingError> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|_| RoutingError::InvalidEncoding("timestamp format failed"))
}
