// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The SQLite-backed [`RouteAliasRegistry`] implementation (v1.0/phase-6
//! milestone 6.1).
//!
//! `SqliteRouteAliasRegistry` mirrors `SqlitePoolRegistry`: a `RouteAliasStore`
//! over the shared SQLite pool plus an `Arc<dyn AuditLog>`. The store owns the
//! SQL; this layer adds audit emission and actor attribution.
//!
//! **Audit is appended after the row commits** (the pool-registry pattern):
//! [`AuditLog::append`] takes its own connection and cannot enlist in the
//! store's transaction, so the row write commits first, then the event is
//! appended. Operator mutations (`set_alias` / `remove_alias`) carry the acting
//! session; seeding is system-attributed and not audited.

use crate::error::RoutingError;
use crate::registry::RouteAliasRegistry;
use crate::store::RouteAliasStore;
use crate::types::{AliasTarget, RouteAlias, policy_preset_str};
use async_trait::async_trait;
use proxenos_audit::{AuditLog, build_event};
use proxenos_pools::CapabilityClass;
use proxenos_proto::audit as audit_proto;
use proxenos_types::SessionId;
use sqlx::SqlitePool;
use std::sync::Arc;

/// SQLite-backed route-alias registry: a `RouteAliasStore` plus an audit log.
pub struct SqliteRouteAliasRegistry {
    store: RouteAliasStore,
    audit: Arc<dyn AuditLog>,
}

impl SqliteRouteAliasRegistry {
    /// Construct over a `pool` from `proxenos_store::Store::open` (migration
    /// `0006` applied) and the daemon's audit log.
    pub fn new(pool: SqlitePool, audit: Arc<dyn AuditLog>) -> Self {
        Self {
            store: RouteAliasStore::new(pool),
            audit,
        }
    }
}

#[async_trait]
impl RouteAliasRegistry for SqliteRouteAliasRegistry {
    async fn set_alias(&self, alias: RouteAlias, actor: SessionId) -> Result<(), RoutingError> {
        alias.validate()?;
        self.store.set_alias(&alias).await?;
        let payload = audit_proto::RouteAliasSetPayload {
            name: alias.name.clone(),
            target_kind: alias.target.kind_str().to_string(),
            target_value: alias.target.value_str(),
            policy: alias
                .policy
                .map(policy_preset_str)
                .unwrap_or("")
                .to_string(),
            allow_hosted: alias.allow_hosted,
        };
        self.audit
            .append(build_event(payload, None, Some(actor), None, None))
            .await?;
        Ok(())
    }

    async fn remove_alias(&self, name: &str, actor: SessionId) -> Result<bool, RoutingError> {
        let existed = self.store.remove_alias(name).await?;
        if existed {
            let payload = audit_proto::RouteAliasRemovedPayload {
                name: name.to_string(),
            };
            self.audit
                .append(build_event(payload, None, Some(actor), None, None))
                .await?;
        }
        Ok(existed)
    }

    async fn get_alias(&self, name: &str) -> Result<Option<RouteAlias>, RoutingError> {
        self.store.get_alias(name).await
    }

    async fn list_aliases(&self) -> Result<Vec<RouteAlias>, RoutingError> {
        self.store.list_aliases().await
    }

    async fn seed_default_aliases(&self) -> Result<u32, RoutingError> {
        let mut inserted = 0;
        for alias in default_aliases() {
            if self.store.insert_alias_if_absent(&alias).await? {
                inserted += 1;
            }
        }
        Ok(inserted)
    }
}

/// The seeded default aliases: one class floor per capability class, named with
/// the `proxenos/` prefix (decision 2). No policy override, `allow_hosted =
/// false` — the seeded aliases never opt into hosted routing. Exported so the
/// daemon (6.3) and tests share one source of truth.
pub fn default_aliases() -> Vec<RouteAlias> {
    [
        ("proxenos/small", CapabilityClass::Small),
        ("proxenos/mid", CapabilityClass::Mid),
        ("proxenos/large", CapabilityClass::Large),
        ("proxenos/frontier", CapabilityClass::Frontier),
    ]
    .into_iter()
    .map(|(name, class)| RouteAlias {
        name: name.to_string(),
        target: AliasTarget::Class(class),
        policy: None,
        allow_hosted: false,
    })
    .collect()
}
