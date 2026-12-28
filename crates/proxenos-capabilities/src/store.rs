// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! SQLite-backed persistence for capabilities and templates.
//!
//! `CapabilityStore` is a thin wrapper around the shared
//! `proxenos_store::Store` pool — it holds no state of its own. The
//! engine in milestone 2.4 composes `CapabilityStore` with an
//! `Arc<dyn AuditLog>` to add the audit-emission and check semantics.
//!
//! Writes use `BEGIN IMMEDIATE` / `COMMIT` to take SQLite's reserved
//! lock atomically; revocation cascades use a recursive CTE on
//! `parent_id` so a single round-trip marks the entire subtree.

use crate::codec::{
    binding_kind_from_str, binding_kind_str, decode_grant, encode_grant, grant_kind_str,
};
use crate::error::CapabilityError;
use crate::seal::MintPermit;
use crate::{BindingKind, Capability, CapabilityTemplate};
use proxenos_types::{CapabilityId, CapabilityTemplateId, SessionId, TaskId, UserId};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

const CAP_COLUMNS: &str = "id, parent_id, grant_kind, grant_payload, owner_user, \
     bound_to_task, bound_to_session, issued_by_session, \
     issued_at, expires_at, revoked_at, revoke_reason, label";

const TEMPLATE_COLUMNS: &str = "id, role_id, grant_kind, grant_payload, binding_kind, \
     label_prefix, introduced_in_version, created_at";

/// Internal store handle wrapping the shared SQLite pool. Public to the
/// crate but not re-exported from `lib.rs` — the engine in 2.4 owns
/// access. Other crates should always go through the engine.
pub struct CapabilityStore {
    pool: SqlitePool,
}

impl CapabilityStore {
    /// Construct a new store over `pool`. The pool must come from
    /// `proxenos_store::Store::open`, which has already applied
    /// migration 0003.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    // ---- capability rows ----------------------------------------------------

    /// Insert a new capability row. The caller is responsible for
    /// generating the `id` (typically a UUID v4); the engine in 2.4
    /// will own that policy.
    ///
    /// `_permit` is the mint's seal check, still holding the lock it was read
    /// under: borrowed for the whole insert, so when this returns `Ok` the row
    /// landed before the permit's seal could take another session. A future
    /// dropped mid-insert promises less: sqlx runs the statement on the
    /// connection's own thread, so the row can still land after the permit is
    /// gone. The permit is not compared with `cap` ([`MintPermit`]).
    ///
    /// Without one it does not compile ([`MintPermit`] has the version that
    /// does):
    ///
    /// ```compile_fail,E0061
    /// use proxenos_capabilities::store::CapabilityStore;
    /// use proxenos_capabilities::{Capability, CapabilityError};
    ///
    /// async fn mint(store: &CapabilityStore, cap: &Capability) -> Result<(), CapabilityError> {
    ///     store.insert_capability(cap).await
    /// }
    /// ```
    pub async fn insert_capability(
        &self,
        _permit: &MintPermit<'_>,
        cap: &Capability,
    ) -> Result<(), CapabilityError> {
        validate_binding(cap.bound_to_task.is_some(), cap.bound_to_session.is_some())?;
        let payload = encode_grant(&cap.grant);
        let kind = grant_kind_str(&cap.grant);

        sqlx::query(
            "INSERT INTO capabilities (\
                id, parent_id, grant_kind, grant_payload, owner_user, \
                bound_to_task, bound_to_session, issued_by_session, \
                issued_at, expires_at, revoked_at, revoke_reason, label) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(cap.id.0.to_string())
        .bind(cap.parent_id.map(|id| id.0.to_string()))
        .bind(kind)
        .bind(payload)
        .bind(cap.owner_user.0.to_string())
        .bind(cap.bound_to_task.map(|id| id.0.to_string()))
        .bind(cap.bound_to_session.map(|id| id.0.to_string()))
        .bind(cap.issued_by_session.0.to_string())
        .bind(format_ts(cap.issued_at)?)
        .bind(cap.expires_at.map(format_ts).transpose()?)
        .bind(cap.revoked_at.map(format_ts).transpose()?)
        .bind(cap.revoke_reason.clone())
        .bind(&cap.label)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch a capability by id. Returns `None` if the row does not
    /// exist (the engine maps this to [`CapabilityError::NotFound`]).
    pub async fn get_capability(
        &self,
        id: CapabilityId,
    ) -> Result<Option<Capability>, CapabilityError> {
        let row: Option<CapabilityRow> = sqlx::query_as::<_, CapabilityRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CAP_COLUMNS} FROM capabilities WHERE id = ?"),
        ))
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(CapabilityRow::into_capability).transpose()
    }

    /// Capabilities currently bound to `session`. Includes revoked rows
    /// so callers can render audit history; the engine filters at check
    /// time.
    pub async fn list_by_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<Capability>, CapabilityError> {
        let rows: Vec<CapabilityRow> = sqlx::query_as::<_, CapabilityRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CAP_COLUMNS} FROM capabilities WHERE bound_to_session = ?"),
        ))
        .bind(session.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(CapabilityRow::into_capability)
            .collect()
    }

    /// What a session close needs from each LIVE capability bound to
    /// `session`, one entry per row (owed/release-readiness/t13/15).
    ///
    /// It never reads the grant, and a row whose id or owner it cannot read is
    /// its own `Err`, with the id as stored (or `unreadable`).
    /// [`Self::list_by_session`] decodes every row whole and stops at the first
    /// it cannot, so one grant written by a newer daemon would leave every other
    /// capability of a closing session live.
    pub(crate) async fn list_live_for_close(
        &self,
        session: SessionId,
    ) -> Result<Vec<Result<LiveCapability, (String, CapabilityError)>>, CapabilityError> {
        let rows = sqlx::query(
            "SELECT id, parent_id, owner_user FROM capabilities \
             WHERE bound_to_session = ? AND revoked_at IS NULL",
        )
        .bind(session.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        // Each column is decoded here, not by `fetch_all` into a typed row: a
        // column that is not text would fail the read of every row.
        Ok(rows
            .iter()
            .map(|row| {
                LiveCapability::read(row).map_err(|e| {
                    let id = row.try_get("id");
                    (id.unwrap_or_else(|_| "unreadable".to_string()), e)
                })
            })
            .collect())
    }

    /// Capabilities currently bound to `task`.
    pub async fn list_by_task(&self, task: TaskId) -> Result<Vec<Capability>, CapabilityError> {
        let rows: Vec<CapabilityRow> = sqlx::query_as::<_, CapabilityRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CAP_COLUMNS} FROM capabilities WHERE bound_to_task = ?"),
        ))
        .bind(task.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(CapabilityRow::into_capability)
            .collect()
    }

    /// All capabilities owned by `user` (any binding).
    pub async fn list_by_user(&self, user: UserId) -> Result<Vec<Capability>, CapabilityError> {
        let rows: Vec<CapabilityRow> = sqlx::query_as::<_, CapabilityRow>(sqlx::AssertSqlSafe(
            format!("SELECT {CAP_COLUMNS} FROM capabilities WHERE owner_user = ?"),
        ))
        .bind(user.0.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(CapabilityRow::into_capability)
            .collect()
    }

    /// The user's LIVE, USER-bound capabilities of the given grant kinds
    /// (gortyn/4.4): not revoked, bound to neither a session nor a task.
    /// Expiry is NOT filtered here — it is a clock read, and the one caller
    /// evaluates it against the same instant it judges the rest of the row by.
    ///
    /// The predicate is `idx_capabilities_active`'s own
    /// (`owner_user, revoked_at WHERE revoked_at IS NULL`), so SQLite serves
    /// it from that partial index rather than walking every row the user has
    /// ever held — measured on a live store holding 57,273 rows for one owner,
    /// 13 of them live.
    ///
    /// **The kind filter is applied to the stored discriminant column BEFORE
    /// the payload is decoded**, and that is the load-bearing part: the
    /// row-to-capability `collect` short-circuits, so ONE
    /// row this build cannot decode — a grant variant appended by a newer
    /// daemon, say — would otherwise turn every lookup into an `Err` for the
    /// life of that row. Filtering first means only a row of a kind the caller
    /// asked for can do that.
    pub async fn list_live_user_bound(
        &self,
        user: UserId,
        grant_kinds: &[&str],
    ) -> Result<Vec<Capability>, CapabilityError> {
        let rows: Vec<CapabilityRow> =
            sqlx::query_as::<_, CapabilityRow>(sqlx::AssertSqlSafe(format!(
                "SELECT {CAP_COLUMNS} FROM capabilities \
             WHERE owner_user = ? AND revoked_at IS NULL \
             AND bound_to_session IS NULL AND bound_to_task IS NULL"
            )))
            .bind(user.0.to_string())
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter()
            .filter(|row| grant_kinds.contains(&row.grant_kind.as_str()))
            .map(CapabilityRow::into_capability)
            .collect()
    }

    /// Mark a single capability revoked. Does not cascade — use
    /// [`Self::mark_descendants_revoked`] for that.
    pub async fn mark_revoked(
        &self,
        id: CapabilityId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<(), CapabilityError> {
        sqlx::query(
            "UPDATE capabilities SET revoked_at = ?, revoke_reason = ? \
             WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(format_ts(at)?)
        .bind(reason)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Mark `root` and every descendant via `parent_id` as revoked in a
    /// single `BEGIN IMMEDIATE` / `COMMIT` transaction.
    ///
    /// Returns the [`CapabilityId`]s of rows newly-revoked by this call
    /// (already-revoked rows are excluded; idempotent on a second
    /// call). The list is in walk order with the root first.
    pub async fn mark_descendants_revoked(
        &self,
        root: CapabilityId,
        at: OffsetDateTime,
        reason: &str,
    ) -> Result<Vec<CapabilityId>, CapabilityError> {
        // A `Transaction` guard (not a raw BEGIN on a pooled connection): if
        // this future is dropped mid-walk, Drop queues a ROLLBACK, so the next
        // borrower finds no transaction. sqlx makes the guard before it sends
        // the BEGIN, so that holds inside `begin_with` too. Were a transaction
        // left open all the same, the store's pool closes the connection
        // (`Store::open`'s `after_release`).
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        let result = async {
            // Walk the parent_id chain to collect the subtree under `root`.
            // `UNION`, not `UNION ALL`: a damaged parent id can make a loop
            // of parents, and only dropping a row already seen ends the walk.
            // One that never ends would hold the write lock for good.
            let rows: Vec<(String,)> = sqlx::query_as(
                "WITH RECURSIVE subtree(id) AS ( \
                    SELECT id FROM capabilities WHERE id = ? \
                    UNION \
                    SELECT c.id FROM capabilities c \
                    JOIN subtree s ON c.parent_id = s.id \
                 ) \
                 SELECT id FROM subtree",
            )
            .bind(root.0.to_string())
            .fetch_all(&mut *tx)
            .await?;

            if rows.is_empty() {
                return Err(CapabilityError::NotFound);
            }

            let ts = format_ts(at)?;
            let mut newly_revoked: Vec<CapabilityId> = Vec::new();
            for (id,) in &rows {
                let res = sqlx::query(
                    "UPDATE capabilities SET revoked_at = ?, revoke_reason = ? \
                     WHERE id = ? AND revoked_at IS NULL",
                )
                .bind(&ts)
                .bind(reason)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                if res.rows_affected() > 0 {
                    let parsed = parse_uuid(id, "capability id")?;
                    newly_revoked.push(CapabilityId(parsed));
                }
            }
            Ok::<Vec<CapabilityId>, CapabilityError>(newly_revoked)
        }
        .await;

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

    // ---- template rows -------------------------------------------------------

    /// Insert a new template row. The `introduced_in_version`
    /// field on `template` is persisted verbatim into the
    /// `capability_templates.introduced_in_version` column; it
    /// should be a semver string matching the workspace version
    /// at the time the template was first defined in code.
    pub async fn insert_template(
        &self,
        template: &CapabilityTemplate,
        created_at: OffsetDateTime,
    ) -> Result<(), CapabilityError> {
        let payload = encode_grant(&template.grant);
        let kind = grant_kind_str(&template.grant);
        let binding = binding_kind_str(template.binding_kind);
        sqlx::query(
            "INSERT INTO capability_templates (\
                id, role_id, grant_kind, grant_payload, binding_kind, \
                label_prefix, introduced_in_version, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(template.id.0.to_string())
        .bind(&template.role_id)
        .bind(kind)
        .bind(payload)
        .bind(binding)
        .bind(&template.label_prefix)
        .bind(&template.introduced_in_version)
        .bind(format_ts(created_at)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch a template by id.
    pub async fn get_template(
        &self,
        id: CapabilityTemplateId,
    ) -> Result<Option<CapabilityTemplate>, CapabilityError> {
        let row: Option<TemplateRow> = sqlx::query_as::<_, TemplateRow>(sqlx::AssertSqlSafe(
            format!("SELECT {TEMPLATE_COLUMNS} FROM capability_templates WHERE id = ?"),
        ))
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(TemplateRow::into_template).transpose()
    }

    /// All templates attached to `role_id`.
    pub async fn list_templates_for_role(
        &self,
        role_id: &str,
    ) -> Result<Vec<CapabilityTemplate>, CapabilityError> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT ");
        qb.push(TEMPLATE_COLUMNS);
        qb.push(" FROM capability_templates WHERE role_id = ");
        qb.push_bind(role_id.to_string());
        let rows: Vec<TemplateRow> = qb
            .build_query_as::<TemplateRow>()
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TemplateRow::into_template).collect()
    }

    /// Templates filtered by role + binding kind. The engine uses this
    /// path during session/task creation to find the templates it
    /// should instantiate.
    pub async fn list_templates_for_role_binding(
        &self,
        role_id: &str,
        binding: BindingKind,
    ) -> Result<Vec<CapabilityTemplate>, CapabilityError> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT ");
        qb.push(TEMPLATE_COLUMNS);
        qb.push(" FROM capability_templates WHERE role_id = ");
        qb.push_bind(role_id.to_string());
        qb.push(" AND binding_kind = ");
        qb.push_bind(binding_kind_str(binding).to_string());
        let rows: Vec<TemplateRow> = qb
            .build_query_as::<TemplateRow>()
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TemplateRow::into_template).collect()
    }
}

// =============================================================================
// Row → struct conversions
// =============================================================================

#[derive(sqlx::FromRow, Debug)]
struct CapabilityRow {
    id: String,
    parent_id: Option<String>,
    grant_kind: String,
    grant_payload: Vec<u8>,
    owner_user: String,
    bound_to_task: Option<String>,
    bound_to_session: Option<String>,
    issued_by_session: String,
    issued_at: String,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    revoke_reason: Option<String>,
    label: String,
}

impl CapabilityRow {
    fn into_capability(self) -> Result<Capability, CapabilityError> {
        let grant = decode_grant(&self.grant_payload)?;
        if grant_kind_str(&grant) != self.grant_kind {
            return Err(CapabilityError::InvalidBinding(
                "grant_kind disagrees with grant_payload",
            ));
        }
        let id = parse_uuid(&self.id, "capability id")?;
        let parent_id = self
            .parent_id
            .as_deref()
            .map(|s| parse_uuid(s, "capability parent_id"))
            .transpose()?
            .map(CapabilityId);
        let owner = parse_uuid(&self.owner_user, "owner_user")?;
        let bound_to_task = self
            .bound_to_task
            .as_deref()
            .map(|s| parse_uuid(s, "bound_to_task"))
            .transpose()?
            .map(TaskId);
        let bound_to_session = self
            .bound_to_session
            .as_deref()
            .map(|s| parse_uuid(s, "bound_to_session"))
            .transpose()?
            .map(SessionId);
        let issued_by = parse_uuid(&self.issued_by_session, "issued_by_session")?;
        Ok(Capability {
            id: CapabilityId(id),
            parent_id,
            grant,
            bound_to_task,
            bound_to_session,
            owner_user: UserId(owner),
            issued_by_session: SessionId(issued_by),
            issued_at: parse_ts(&self.issued_at)?,
            expires_at: self.expires_at.as_deref().map(parse_ts).transpose()?,
            revoked_at: self.revoked_at.as_deref().map(parse_ts).transpose()?,
            revoke_reason: self.revoke_reason,
            label: self.label,
        })
    }
}

#[derive(sqlx::FromRow, Debug)]
struct TemplateRow {
    id: String,
    role_id: String,
    grant_kind: String,
    grant_payload: Vec<u8>,
    binding_kind: String,
    label_prefix: String,
    introduced_in_version: String,
    #[allow(dead_code)]
    created_at: String,
}

impl TemplateRow {
    fn into_template(self) -> Result<CapabilityTemplate, CapabilityError> {
        let grant = decode_grant(&self.grant_payload)?;
        if grant_kind_str(&grant) != self.grant_kind {
            return Err(CapabilityError::InvalidBinding(
                "template grant_kind disagrees with grant_payload",
            ));
        }
        let binding_kind = binding_kind_from_str(&self.binding_kind).ok_or(
            CapabilityError::InvalidBinding("template binding_kind unrecognized"),
        )?;
        Ok(CapabilityTemplate {
            id: CapabilityTemplateId(parse_uuid(&self.id, "template id")?),
            role_id: self.role_id,
            grant,
            binding_kind,
            label_prefix: self.label_prefix,
            introduced_in_version: self.introduced_in_version,
        })
    }
}

/// One live capability, as a session close reads it: enough to find the roots
/// and to name each one's owner on its rows.
pub(crate) struct LiveCapability {
    pub(crate) id: CapabilityId,
    /// Its own `Result`: a close can revoke the row without it.
    pub(crate) parent_id: Result<Option<CapabilityId>, CapabilityError>,
    pub(crate) owner_user: UserId,
}

impl LiveCapability {
    fn read(row: &sqlx::sqlite::SqliteRow) -> Result<Self, CapabilityError> {
        let id: String = row.try_get("id")?;
        let owner_user: String = row.try_get("owner_user")?;
        Ok(Self {
            id: CapabilityId(parse_uuid(&id, "capability id")?),
            parent_id: Self::read_parent(row),
            owner_user: UserId(parse_uuid(&owner_user, "owner_user")?),
        })
    }

    fn read_parent(row: &sqlx::sqlite::SqliteRow) -> Result<Option<CapabilityId>, CapabilityError> {
        let parent_id: Option<String> = row.try_get("parent_id")?;
        Ok(parent_id
            .map(|s| parse_uuid(&s, "capability parent_id"))
            .transpose()?
            .map(CapabilityId))
    }
}

// =============================================================================
// Small helpers
// =============================================================================

fn validate_binding(has_task: bool, has_session: bool) -> Result<(), CapabilityError> {
    if has_task && has_session {
        Err(CapabilityError::InvalidBinding(
            "capability has both bound_to_task and bound_to_session",
        ))
    } else {
        Ok(())
    }
}

fn parse_uuid(s: &str, ctx: &'static str) -> Result<Uuid, CapabilityError> {
    Uuid::parse_str(s).map_err(|_| CapabilityError::InvalidBinding(ctx_msg(ctx)))
}

fn ctx_msg(ctx: &'static str) -> &'static str {
    // Squash dynamic context to a static string the error type accepts.
    // Distinguishing the field at runtime would only matter for logging
    // and the row-corruption case is already vanishingly rare; keep the
    // signal at "which UUID column failed" via the literal.
    match ctx {
        "capability id" => "stored capability id is not a UUID",
        "capability parent_id" => "stored capability parent_id is not a UUID",
        "owner_user" => "stored owner_user is not a UUID",
        "bound_to_task" => "stored bound_to_task is not a UUID",
        "bound_to_session" => "stored bound_to_session is not a UUID",
        "issued_by_session" => "stored issued_by_session is not a UUID",
        "template id" => "stored template id is not a UUID",
        _ => "stored UUID column is malformed",
    }
}

fn format_ts(t: OffsetDateTime) -> Result<String, CapabilityError> {
    proxenos_store::format_rfc3339(t)
        .map_err(|_| CapabilityError::InvalidBinding("timestamp format failed"))
}

fn parse_ts(s: &str) -> Result<OffsetDateTime, CapabilityError> {
    proxenos_store::parse_rfc3339(s)
        .map_err(|_| CapabilityError::InvalidBinding("timestamp parse failed"))
}
