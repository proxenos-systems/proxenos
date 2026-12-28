// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Default capability templates seeded by the daemon on every startup.
//!
//! Templates are role-bound, parameter-free descriptions that the
//! engine instantiates into concrete capabilities at session/task
//! creation. Each template carries `introduced_in_version` — the
//! version era the template belongs to (for pre-1.0 phase work, the
//! owning v1.0 phase's close version per the phase-tracked versioning
//! convention in CLAUDE.md).
//!
//! Seeding is idempotent: the engine's
//! [`crate::CapabilityEngineImpl::seed_default_templates`] checks the
//! existing template rows for an exact `(role_id, grant_kind,
//! binding_kind, encoded grant payload)` match before inserting.
//! Future daemon versions extend the set; older versions never delete
//! or update rows they don't recognise.

use crate::grant::CapabilityGrant;
use crate::{BindingKind, CapabilityTemplate};
use proxenos_types::CapabilityTemplateId;
use uuid::Uuid;

/// Workspace version under which the pre-0.0.2 template set
/// (originally introduced across Phase 1 and Phase 2 PRDs) was
/// defined. The full set is stamped with this version retroactively
/// because the workspace did not previously track per-template
/// versioning. Future daemons that bump the workspace version
/// continue to skip these rows on idempotent re-seed.
const PRE_VERSIONED_BASELINE: &str = "0.0.1";

/// Workspace version that introduced the credential broker's
/// templates (Phase 3 close). The owner role gains
/// `CredentialManage` here.
const CREDENTIALS_BASELINE: &str = "0.0.2";

/// Workspace version that introduced the sandbox-management
/// templates (foundation phase-4 / milestone 4.8). The owner role
/// gains `SandboxLifecycle` here. `SandboxExec` is intentionally NOT
/// seeded — it is minted per-sandbox via `IssueCapability` (you name
/// the sandbox patterns), the same way `CredentialUse` is minted per
/// handle.
const SANDBOX_BASELINE: &str = "0.0.3";

/// Version era of the pool-registry template (`PoolManage`,
/// v1.0/phase-1). Stamped `"0.1.0"` — its owning phase's close version —
/// per CLAUDE.md's phase-tracked versioning convention (the pre-1.0
/// minor tracks the v1.0 phase number; phase-work templates take the
/// owning phase's close version, regardless of when during the phase
/// they land in code). v1.0/phase-1 closes at `0.1.0` (milestone 1.7);
/// the stamp records that era even though the template was authored
/// while the workspace was still `0.0.4`.
const POOL_REGISTRY_BASELINE: &str = "0.1.0";

/// Version era of the harness-recipe template (`RecipeManage`,
/// v1.0/phase-4). Stamped `"0.4.0"` — its owning phase's close version —
/// per the same phase-tracked convention as `POOL_REGISTRY_BASELINE`:
/// the stamp records the era the template belongs to, regardless of the
/// workspace version at the moment it lands in code.
const RECIPE_REGISTRY_BASELINE: &str = "0.4.0";

/// Build the default template set. The returned list is passed to
/// [`crate::CapabilityEngineImpl::seed_default_templates`].
///
/// The template `id` is freshly generated on each call: the seeder
/// matches on payload-content equality (role, grant kind, binding,
/// encoded grant), not on the id. Two daemons calling this function
/// against the same database will see each other's rows as duplicates
/// and skip them.
///
/// `agent_admin` is intentionally absent — it is reserved for the
/// hierarchical-orchestration follow-on and ships no templates yet.
pub fn default_templates() -> Vec<CapabilityTemplate> {
    owner_templates()
        .into_iter()
        .chain(operator_templates())
        .chain(observer_templates())
        .collect()
}

fn owner_templates() -> Vec<CapabilityTemplate> {
    vec![
        template(
            "owner",
            CapabilityGrant::SystemMetadata,
            BindingKind::SessionBound,
            "owner.system_metadata.session.",
            PRE_VERSIONED_BASELINE,
        ),
        template(
            "owner",
            CapabilityGrant::SystemMetadata,
            BindingKind::TaskBound,
            "owner.system_metadata.task.",
            PRE_VERSIONED_BASELINE,
        ),
        template(
            "owner",
            CapabilityGrant::CapabilityIssue,
            BindingKind::SessionBound,
            "owner.capability_issue.session.",
            PRE_VERSIONED_BASELINE,
        ),
        template(
            "owner",
            CapabilityGrant::TaskManage,
            BindingKind::SessionBound,
            "owner.task_manage.session.",
            PRE_VERSIONED_BASELINE,
        ),
        // Phase 3 (workspace 0.0.2): owner gains the right to
        // manage credentials. CredentialUse is intentionally NOT
        // template-seeded -- it is issued explicitly per handle
        // (see `docs/foundation/phase-3-credential-broker.md`
        // §"Phase 3 capability templates").
        template(
            "owner",
            CapabilityGrant::CredentialManage,
            BindingKind::SessionBound,
            "owner.credential_manage.session.",
            CREDENTIALS_BASELINE,
        ),
        // Phase 4 (workspace 0.0.3 / milestone 4.8): owner gains the
        // right to create, signal, and destroy sandboxes.
        // SandboxExec is intentionally NOT seeded (minted per-sandbox;
        // see SANDBOX_BASELINE). byzantion/phase-8: the grant carries the
        // MAXIMAL allowed-tier set — the owner may create any tier;
        // recipe_launch attenuates per its declared tier. byzantion/9.11:
        // maximal on the writable-binds axis too — enforcement is inert
        // for the single-seat owner; recipe_launch narrows per launch.
        template(
            "owner",
            CapabilityGrant::sandbox_lifecycle_all(),
            BindingKind::SessionBound,
            "owner.sandbox_lifecycle.session.",
            SANDBOX_BASELINE,
        ),
        // v1.0/phase-1 (0.1.0 era): owner gains the pool-registry
        // management surface. Reads are PoolManage-gated too (global
        // infrastructure; no owner scoping) -- see the v1.0/phase-1 PRD. The
        // gate itself is wired in milestone 1.5; the grant is seeded here.
        template(
            "owner",
            CapabilityGrant::PoolManage,
            BindingKind::SessionBound,
            "owner.pool_manage.session.",
            POOL_REGISTRY_BASELINE,
        ),
        // v1.0/phase-4 (0.4.0 era): owner gains the harness-recipe
        // surface (register/remove/list/get/launch). Reads are
        // RecipeManage-gated too (global infrastructure; no owner
        // scoping), the PoolManage precedent. The dispatch gate and
        // recipe_launch are wired in milestones 4.3/4.5; the grant is
        // seeded here.
        template(
            "owner",
            CapabilityGrant::RecipeManage,
            BindingKind::SessionBound,
            "owner.recipe_manage.session.",
            RECIPE_REGISTRY_BASELINE,
        ),
    ]
}

fn operator_templates() -> Vec<CapabilityTemplate> {
    vec![
        template(
            "operator",
            CapabilityGrant::SystemMetadata,
            BindingKind::SessionBound,
            "operator.system_metadata.session.",
            PRE_VERSIONED_BASELINE,
        ),
        template(
            "operator",
            CapabilityGrant::TaskManage,
            BindingKind::SessionBound,
            "operator.task_manage.session.",
            PRE_VERSIONED_BASELINE,
        ),
    ]
}

fn observer_templates() -> Vec<CapabilityTemplate> {
    vec![template(
        "observer",
        CapabilityGrant::SystemMetadata,
        BindingKind::SessionBound,
        "observer.system_metadata.session.",
        PRE_VERSIONED_BASELINE,
    )]
}

fn template(
    role_id: &str,
    grant: CapabilityGrant,
    binding_kind: BindingKind,
    label_prefix: &str,
    introduced_in_version: &str,
) -> CapabilityTemplate {
    CapabilityTemplate {
        id: CapabilityTemplateId(Uuid::new_v4()),
        role_id: role_id.to_string(),
        grant,
        binding_kind,
        label_prefix: label_prefix.to_string(),
        introduced_in_version: introduced_in_version.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_set_has_expected_per_role_counts() {
        let templates = default_templates();
        let count_for = |role: &str| templates.iter().filter(|t| t.role_id == role).count();
        // owner: 4 pre-versioned + CredentialManage (0.0.2) +
        // SandboxLifecycle (0.0.3) + PoolManage (0.1.0) + RecipeManage
        // (0.4.0) = 8 total (7 session-bound, 1 task-bound
        // SystemMetadata).
        assert_eq!(count_for("owner"), 8);
        assert_eq!(count_for("operator"), 2);
        assert_eq!(count_for("observer"), 1);
        assert_eq!(count_for("agent_admin"), 0);
    }

    #[test]
    fn owner_has_both_session_and_task_system_metadata() {
        let templates = default_templates();
        let owner_sysmeta: Vec<_> = templates
            .iter()
            .filter(|t| t.role_id == "owner")
            .filter(|t| matches!(t.grant, CapabilityGrant::SystemMetadata))
            .map(|t| t.binding_kind)
            .collect();
        assert!(owner_sysmeta.contains(&BindingKind::SessionBound));
        assert!(owner_sysmeta.contains(&BindingKind::TaskBound));
    }

    #[test]
    fn pre_versioned_templates_carry_baseline_version() {
        // Every template that's not a post-0.0.1 addition
        // (CredentialManage in 0.0.2, SandboxLifecycle in 0.0.3,
        // PoolManage in 0.1.0, RecipeManage in 0.4.0) should carry the
        // PRE_VERSIONED_BASELINE stamp.
        let templates = default_templates();
        for t in &templates {
            if matches!(
                t.grant,
                CapabilityGrant::CredentialManage
                    | CapabilityGrant::SandboxLifecycle { .. }
                    | CapabilityGrant::PoolManage
                    | CapabilityGrant::RecipeManage
            ) {
                continue;
            }
            assert_eq!(
                t.introduced_in_version, PRE_VERSIONED_BASELINE,
                "template {} ({}, {:?}) should be stamped {PRE_VERSIONED_BASELINE}",
                t.label_prefix, t.role_id, t.binding_kind
            );
        }
    }

    #[test]
    fn credential_manage_carries_0_0_2_version() {
        let templates = default_templates();
        let cred_manage: Vec<_> = templates
            .iter()
            .filter(|t| matches!(t.grant, CapabilityGrant::CredentialManage))
            .collect();
        assert_eq!(
            cred_manage.len(),
            1,
            "expected exactly one CredentialManage template (owner)"
        );
        assert_eq!(cred_manage[0].role_id, "owner");
        assert_eq!(cred_manage[0].binding_kind, BindingKind::SessionBound);
        assert_eq!(cred_manage[0].introduced_in_version, CREDENTIALS_BASELINE);
        assert_eq!(
            cred_manage[0].label_prefix,
            "owner.credential_manage.session."
        );
    }

    #[test]
    fn sandbox_lifecycle_seeded_owner_only_at_0_0_3() {
        let templates = default_templates();
        let sandbox: Vec<_> = templates
            .iter()
            .filter(|t| matches!(t.grant, CapabilityGrant::SandboxLifecycle { .. }))
            .collect();
        assert_eq!(
            sandbox.len(),
            1,
            "expected exactly one SandboxLifecycle template (owner, session-bound)"
        );
        assert_eq!(sandbox[0].role_id, "owner");
        assert_eq!(sandbox[0].binding_kind, BindingKind::SessionBound);
        assert_eq!(sandbox[0].introduced_in_version, SANDBOX_BASELINE);
        assert_eq!(sandbox[0].label_prefix, "owner.sandbox_lifecycle.session.");
        // SandboxExec is never template-seeded (minted per-sandbox).
        assert!(
            !templates
                .iter()
                .any(|t| matches!(t.grant, CapabilityGrant::SandboxExec { .. })),
            "SandboxExec must not be seeded as a template"
        );
    }

    /// gortyn/2.2: `SshDial` is never template-seeded — it is minted two
    /// ways, never standing: `proxenos-ssh` mints a single-target instance
    /// per dial through the session's `CapabilityIssue` (the `SandboxExec`
    /// discipline), and `recipe_launch` pre-issues one session-bound instance
    /// over exactly a recipe's declared seats (gortyn/5.1 P5-1b). So no role
    /// holds standing dial authority and the owner set stays at 8.
    #[test]
    fn ssh_dial_is_never_template_seeded() {
        assert!(
            !default_templates()
                .iter()
                .any(|t| matches!(t.grant, CapabilityGrant::SshDial { .. })),
            "SshDial must not be seeded as a template"
        );
    }

    /// gortyn/4.3: `AgentForward` is never template-seeded — `recipe_launch`
    /// pre-issues a single-target instance from the recipe's declared
    /// target, or an owner issues one User-bound to arm the host door, so
    /// no role holds standing forwarding authority and the owner set stays
    /// at 8.
    #[test]
    fn agent_forward_is_never_template_seeded() {
        assert!(
            !default_templates()
                .iter()
                .any(|t| matches!(t.grant, CapabilityGrant::AgentForward { .. })),
            "AgentForward must not be seeded as a template"
        );
    }

    /// future/0102: `Keryx` is never template-seeded. proxd mints it for
    /// itself, so no role holds it and the owner set stays at 8.
    #[test]
    fn keryx_is_never_template_seeded() {
        assert!(
            !default_templates()
                .iter()
                .any(|t| matches!(t.grant, CapabilityGrant::Keryx)),
            "Keryx must not be seeded as a template"
        );
    }

    #[test]
    fn pool_manage_seeded_owner_only_at_0_1_0() {
        let templates = default_templates();
        let pool: Vec<_> = templates
            .iter()
            .filter(|t| matches!(t.grant, CapabilityGrant::PoolManage))
            .collect();
        assert_eq!(
            pool.len(),
            1,
            "expected exactly one PoolManage template (owner, session-bound)"
        );
        assert_eq!(pool[0].role_id, "owner");
        assert_eq!(pool[0].binding_kind, BindingKind::SessionBound);
        assert_eq!(pool[0].introduced_in_version, POOL_REGISTRY_BASELINE);
        assert_eq!(pool[0].label_prefix, "owner.pool_manage.session.");
    }

    #[test]
    fn recipe_manage_seeded_owner_only_at_0_4_0() {
        let templates = default_templates();
        let recipe: Vec<_> = templates
            .iter()
            .filter(|t| matches!(t.grant, CapabilityGrant::RecipeManage))
            .collect();
        assert_eq!(
            recipe.len(),
            1,
            "expected exactly one RecipeManage template (owner, session-bound)"
        );
        assert_eq!(recipe[0].role_id, "owner");
        assert_eq!(recipe[0].binding_kind, BindingKind::SessionBound);
        assert_eq!(recipe[0].introduced_in_version, RECIPE_REGISTRY_BASELINE);
        assert_eq!(recipe[0].label_prefix, "owner.recipe_manage.session.");
    }
}
