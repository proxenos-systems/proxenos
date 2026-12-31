// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite persistence for the harness-recipe registry (v1.0/phase-4
//! milestone 4.2).
//!
//! `RecipeStore` is a thin wrapper around the shared `proxenos_store::Store`
//! pool — it holds no state of its own and is unaware of capabilities and
//! the audit log. [`crate::registry_impl::SqliteRecipeRegistry`] composes it
//! with an `Arc<dyn AuditLog>` to add audit emission and actor attribution
//! (the `PoolStore` / `SqlitePoolRegistry` split).
//!
//! **Storage shape.** Each row stores the FULL prost `HarnessRecipeProto`
//! in `descriptor_blob` — the authoritative value, decoded (and
//! re-validated) on every read. The duplicated columns (`name`, `enabled`)
//! are a denormalized cache used only for `WHERE` filtering and the
//! enabled-name uniqueness rule (the partial unique index in migration
//! `0005`); blob and columns are written from the same descriptor in one
//! statement so they cannot drift.

use crate::codec::{decode_recipe, encode_recipe};
use crate::error::RecipeError;
use crate::types::HarnessRecipe;
use proxenos_types::RecipeId;
use sqlx::SqlitePool;

/// SQLite-backed persistence for the recipe registry. Public to the crate;
/// the `SqliteRecipeRegistry` in `registry_impl.rs` owns access (other
/// crates go through the registry).
pub struct RecipeStore {
    pool: SqlitePool,
}

impl RecipeStore {
    /// Construct a store over `pool`, which must come from
    /// `proxenos_store::Store::open` (so migration `0005` has been applied).
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- reads --------------------------------------------------------------

    /// Fetch a recipe by id (decoding — and thereby re-validating — its
    /// descriptor blob). `None` if the row does not exist.
    pub async fn get_recipe(&self, id: &RecipeId) -> Result<Option<HarnessRecipe>, RecipeError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT descriptor_blob FROM recipes WHERE id = ?")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(b,)| decode_recipe(&b)).transpose()
    }

    /// All recipes. `include_disabled = false` excludes operator-disabled
    /// recipes.
    pub async fn list_recipes(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<HarnessRecipe>, RecipeError> {
        let by_time = proxenos_store::time_sort_key("created_at");
        let sql = if include_disabled {
            format!("SELECT descriptor_blob FROM recipes ORDER BY {by_time}")
        } else {
            format!("SELECT descriptor_blob FROM recipes WHERE enabled = 1 ORDER BY {by_time}")
        };
        let rows: Vec<(Vec<u8>,)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(|(b,)| decode_recipe(&b)).collect()
    }

    /// A recipe's STORED descriptor bytes, undecoded — what the in-place
    /// update and the delete compare-and-swap on. `None` if no such row.
    pub async fn get_stored(&self, id: &RecipeId) -> Result<Option<Vec<u8>>, RecipeError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT descriptor_blob FROM recipes WHERE id = ?")
                .bind(id.0.to_string())
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(b,)| b))
    }

    // ---- writes -------------------------------------------------------------

    /// Persist a freshly-assembled recipe (the caller — the registry —
    /// assigns the id), returning the content hash of the bytes stored.
    /// Encoding validates the descriptor; the migration's partial unique
    /// index rejects a duplicate enabled name as [`RecipeError::Conflict`].
    ///
    /// gortyn/5.1 P5-1a: a WRITER door for the fleet-seat shape rule —
    /// registration (CLI and app) and default seeding all land here, and
    /// [`Self::update_recipe`] is the second door (release-readiness T13). The
    /// rule is deliberately not in `validate()`, which decode runs too: a
    /// stored pre-rule row must keep decoding and listing, refused only
    /// where it would be used.
    pub async fn insert_recipe(&self, r: &HarnessRecipe) -> Result<String, RecipeError> {
        r.network_policy.check_mesh_shape()?;
        // future/0158: no `localhost` or forbidden-address literal is written.
        r.network_policy.check_write_addresses()?;
        // The guest-path and base-URL rules' writer door, by the same
        // reasoning.
        r.check_guest_mount_paths()?;
        r.check_base_url_userinfo()?;
        let blob = encode_recipe(r)?;
        let now = now_ts()?;
        sqlx::query(
            "INSERT INTO recipes (id, name, enabled, descriptor_blob, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(r.id.0.to_string())
        .bind(&r.name)
        .bind(r.enabled)
        .bind(&blob)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(|e| map_unique(e, "an enabled recipe with this name already exists"))?;
        Ok(crate::hash_of_encoded(&blob))
    }

    /// Replace the descriptor of the row `r.id` names IN PLACE, only while
    /// it still holds `expected` (the stored bytes the caller read): the
    /// compare and the write are ONE statement. Returns the stored-bytes
    /// hash of the new descriptor.
    ///
    /// The writer door for the same rules [`Self::insert_recipe`] runs
    /// (gortyn/5.1 P5-1a's fleet-seat shape, future/0158's write-door address
    /// rule, the guest-path rules and the base URL's no-userinfo rule), so an
    /// update is never a way around them. The address rule judges the
    /// destinations the update adds or changes; a stored row it leaves
    /// unchanged is kept, still lists, and is refused at dial.
    /// A rename onto, or a re-enable beside, another enabled recipe's name is
    /// [`RecipeError::Conflict`];
    /// a lost race is [`RecipeError::Stale`]; a row gone meanwhile is
    /// [`RecipeError::NotFound`].
    pub async fn update_recipe(
        &self,
        r: &HarnessRecipe,
        expected: &[u8],
    ) -> Result<String, RecipeError> {
        r.network_policy.check_mesh_shape()?;
        // future/0158: judge the destinations this update adds or changes;
        // a legacy row it leaves unchanged is kept (refused at dial).
        let stored = decode_recipe(expected)?;
        r.network_policy
            .check_write_addresses_beside(&stored.network_policy)?;
        r.check_guest_mount_paths()?;
        r.check_base_url_userinfo()?;
        let blob = encode_recipe(r)?;
        let now = now_ts()?;
        let done = sqlx::query(
            "UPDATE recipes SET name = ?, enabled = ?, descriptor_blob = ?, updated_at = ? \
             WHERE id = ? AND descriptor_blob = ?",
        )
        .bind(&r.name)
        .bind(r.enabled)
        .bind(&blob)
        .bind(&now)
        .bind(r.id.0.to_string())
        .bind(expected)
        .execute(&self.pool)
        .await
        .map_err(|e| map_unique(e, "an enabled recipe with this name already exists"))?;
        if done.rows_affected() == 0 {
            return Err(self.lost_race(&r.id, STALE).await?);
        }
        Ok(crate::hash_of_encoded(&blob))
    }

    /// Delete a recipe, only while it still holds `expected` (the stored
    /// bytes the caller read and checked), returning its name and the content
    /// hash of those final bytes for the `recipe.removed` audit payload.
    /// [`RecipeError::NotFound`] if the row is gone, [`RecipeError::Stale`]
    /// if it changed since it was read.
    pub async fn remove_recipe(
        &self,
        id: &RecipeId,
        expected: &[u8],
    ) -> Result<(String, String), RecipeError> {
        // Read to the end, not with `fetch_optional`: that stops at the first
        // row, before SQLite commits, and a commit that fails after it is
        // lost. `id` is the primary key, so there is at most one row.
        let mut removed: Vec<(String,)> = sqlx::query_as(
            "DELETE FROM recipes WHERE id = ? AND descriptor_blob = ? RETURNING name",
        )
        .bind(id.0.to_string())
        .bind(expected)
        .fetch_all(&self.pool)
        .await?;
        match removed.pop() {
            Some((name,)) => Ok((name, crate::hash_of_encoded(expected))),
            None => Err(self.lost_race(id, STALE_REMOVE).await?),
        }
    }

    /// Why a compare-and-swap on `id` matched no row: gone, or changed
    /// (reported with `stale`, the door's own way out).
    async fn lost_race(
        &self,
        id: &RecipeId,
        stale: &'static str,
    ) -> Result<RecipeError, RecipeError> {
        Ok(match self.get_stored(id).await? {
            None => RecipeError::NotFound("recipe"),
            Some(_) => RecipeError::Stale(stale),
        })
    }
}

/// The refusal a lost compare-and-swap reports: what happened, and the way
/// out.
pub(crate) const STALE: &str = "the recipe changed since it was loaded, or this client does not \
     know all of its fields; reload it and try again";

/// A remove's lost compare-and-swap: the caller loaded nothing, so the way
/// out is to send the remove again. The delete stays a compare-and-swap on
/// the bytes it read (design R-8), so the hash that `recipe.removed` records
/// is that of the bytes it deleted.
pub(crate) const STALE_REMOVE: &str =
    "the recipe changed while it was being removed; send the remove again";

/// Map a SQLite `UNIQUE`-constraint violation to a typed
/// [`RecipeError::Conflict`]; any other database error stays a
/// [`RecipeError::Storage`]. (The recipe id is a server-assigned v4 UUID, so
/// the only realistic unique violation is the enabled-name index.)
fn map_unique(e: sqlx::Error, ctx: &'static str) -> RecipeError {
    if proxenos_store::is_unique_violation(&e) {
        RecipeError::Conflict(ctx)
    } else {
        RecipeError::Storage(e)
    }
}

/// The current instant as an RFC 3339 `Z` string (the `created_at` /
/// `updated_at` bookkeeping columns; the audit hash commits to its own
/// timestamp separately).
fn now_ts() -> Result<String, RecipeError> {
    proxenos_store::now_rfc3339()
        .map_err(|_| RecipeError::InvalidEncoding("timestamp format failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The delete is a compare-and-swap on the bytes the caller read: a row
    /// changed in between refuses (`Stale`) and is kept; a row gone is
    /// `NotFound`.
    #[tokio::test]
    async fn a_delete_of_changed_bytes_refuses_and_keeps_the_row() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = proxenos_store::Store::open(tmp.path()).await.unwrap();
        let recipes = RecipeStore::new(store.pool().clone());
        let r = crate::claude_code_broker_recipe();
        recipes.insert_recipe(&r).await.unwrap();
        let read = recipes.get_stored(&r.id).await.unwrap().unwrap();

        let mut changed = r.clone();
        changed.recipe_version = "2".into();
        recipes.update_recipe(&changed, &read).await.unwrap();
        let err = recipes.remove_recipe(&r.id, &read).await.unwrap_err();
        // Its own way out: the remove loaded nothing, so "reload" is wrong.
        assert!(
            matches!(err, RecipeError::Stale(m) if m == STALE_REMOVE),
            "{err}"
        );
        assert_eq!(recipes.get_recipe(&r.id).await.unwrap(), Some(changed));

        let now = recipes.get_stored(&r.id).await.unwrap().unwrap();
        let (_, hash) = recipes.remove_recipe(&r.id, &now).await.unwrap();
        assert_eq!(hash, crate::hash_of_encoded(&now));
        let err = recipes.remove_recipe(&r.id, &now).await.unwrap_err();
        assert!(matches!(err, RecipeError::NotFound(_)), "{err}");
    }

    /// The update's compare-and-swap: a write from stale bytes refuses with
    /// nothing written.
    #[tokio::test]
    async fn an_update_from_stale_bytes_refuses() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = proxenos_store::Store::open(tmp.path()).await.unwrap();
        let recipes = RecipeStore::new(store.pool().clone());
        let r = crate::claude_code_broker_recipe();
        recipes.insert_recipe(&r).await.unwrap();
        let read = recipes.get_stored(&r.id).await.unwrap().unwrap();
        let mut first = r.clone();
        first.recipe_version = "2".into();
        recipes.update_recipe(&first, &read).await.unwrap();
        let mut second = r.clone();
        second.recipe_version = "3".into();
        let err = recipes.update_recipe(&second, &read).await.unwrap_err();
        assert!(matches!(err, RecipeError::Stale(_)), "{err}");
        assert_eq!(recipes.get_recipe(&r.id).await.unwrap(), Some(first));
    }
}
