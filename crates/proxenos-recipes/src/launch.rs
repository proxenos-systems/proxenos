// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Launch resolution: a stored [`HarnessRecipe`] plus launch-time
//! [`LaunchParams`] → the [`SandboxSpec`] the foundation create path
//! accepts (v1.0/phase-4 milestone 4.3).
//!
//! This is the pure half of `recipe_launch`: no capability engine, no
//! registries, no I/O — so the whole recipe→spec mapping is unit-testable
//! here. The kernel's `recipe_launch` (proxenos-kernel) wraps it with the
//! pre-issuance (`SandboxLifecycle` from the seeded owner template, a
//! scoped `NetworkPolicy` from the recipe's policy), the create call, the
//! `setup_command` exec, and the `recipe.launched` audit emission.
//!
//! Layering note: resolution deliberately does NOT re-implement gates the
//! create path owns. A recipe whose policy sets `mitm_enabled = true`
//! resolves fine here and is refused by the create-time guardrail
//! (v1.0/3.9) — one enforcement point, never two.

use crate::error::RecipeError;
use crate::types::{ApiFlavor, HarnessRecipe, Lifetime, MountRole};
use proxenos_sandbox::{EnvEntry, EnvValue, Mount, NetworkingMode, SandboxSpec, WasiFeatures};
use proxenos_types::TaskId;
use std::path::PathBuf;
use uuid::Uuid;

/// The value injected as the API key for v1's keyless local backends
/// (oMLX runs keyless on loopback; some harnesses refuse to start with
/// the variable unset, so a recognizable placeholder is injected).
/// Recorded verbatim in the audit trail like any literal env value —
/// deliberately not a secret.
pub const KEYLESS_LOCAL_API_KEY: &str = "proxenos-keyless-local";

/// Launch-time arguments: one host path per [`MountRole`] the recipe's
/// `mount_spec` uses. The recipe stores mount *structure* only — the
/// project directory (and any other host path) is supplied here, never
/// persisted.
#[derive(Debug, Clone, Default)]
pub struct LaunchParams {
    /// `(role, host path)` pairs. Exactly one entry per role the
    /// recipe's `mount_spec` references; a duplicate, missing, or
    /// unused role is rejected (loud beats silent).
    pub host_paths: Vec<(MountRole, PathBuf)>,
}

/// What resolution produces: the assembled spec plus the `owning_task`
/// scoping derived from the recipe's [`Lifetime`].
#[derive(Debug, Clone)]
pub struct ResolvedLaunch {
    /// The spec the foundation create path validates and realizes.
    pub spec: SandboxSpec,
    /// `None` for [`Lifetime::Session`] (session-scoped sandbox);
    /// a freshly-minted task id for [`Lifetime::OneShot`]. The
    /// `sandboxes.owning_task` column has no FK in v1 (the tasks table
    /// is a phase-5 item), so the fresh UUID is purely a scoping handle.
    pub owning_task: Option<TaskId>,
}

/// Resolve `recipe` + `params` into a [`SandboxSpec`].
///
/// - **Mounts**: each `mount_spec` entry binds the host path supplied for
///   its role, read-only unless the recipe marked it `read_write`.
/// - **Env**: the endpoint vars for the recipe's [`ApiFlavor`] are
///   injected first and WIN on a name collision with `extra_env` (the
///   design-notes merge rule); non-colliding `extra_env` entries follow.
/// - **Networking**: `DnsAllowList(recipe.network_policy)` — the recipe's
///   policy is the single source for both launches and tag-60.
/// - **`credential_handles`**: rejected ([`RecipeError::Unsupported`]) —
///   the launch-time handle issuance lands with its first consumer
///   (v1.0/phase-5); the schema field exists for forward-compat.
pub fn resolve_launch(
    recipe: &HarnessRecipe,
    params: &LaunchParams,
) -> Result<ResolvedLaunch, RecipeError> {
    // Defense in depth: the registry validates at write time, but a
    // resolution input may be hand-built (tests, future in-memory paths).
    recipe.validate()?;

    if !recipe.credential_handles.is_empty() {
        return Err(RecipeError::Unsupported(
            "credential_handles launch wiring lands with its first consumer (v1.0/phase-5); \
             v1 recipes must declare none",
        ));
    }

    // ---- params ↔ mount_spec reconciliation (all-or-nothing, loud) ------
    let mut seen_param_roles: Vec<MountRole> = Vec::new();
    for (role, host) in &params.host_paths {
        if seen_param_roles.contains(role) {
            return Err(RecipeError::InvalidLaunchParams(
                "duplicate host path for a mount role",
            ));
        }
        seen_param_roles.push(*role);
        if !host.is_absolute() {
            return Err(RecipeError::InvalidLaunchParams(
                "host path is not absolute",
            ));
        }
        if !recipe.mount_spec.iter().any(|m| m.role == *role) {
            return Err(RecipeError::InvalidLaunchParams(
                "host path supplied for a role the recipe does not mount",
            ));
        }
    }

    let mut mounts = Vec::with_capacity(recipe.mount_spec.len());
    for m in &recipe.mount_spec {
        let host = params
            .host_paths
            .iter()
            .find(|(role, _)| *role == m.role)
            .map(|(_, p)| p.clone())
            .ok_or(RecipeError::InvalidLaunchParams(
                "no host path supplied for a mount role the recipe uses",
            ))?;
        mounts.push(Mount::Bind {
            host,
            guest: m.guest_path.clone(),
            readonly: !m.read_write,
        });
    }
    // The control channel is the platform's, not the recipe author's: a
    // recipe never declares it, but on native-Linux the per-sandbox control
    // socket (and the egress socket hard-linked into the same control dir)
    // enters the guest ONLY through this mount, and the entrypoint's
    // `--daemon` mode is fatal without it. The AVF backend ignores the
    // mount (control rides vsock there) — found by the v1.0/4.7 youki
    // live run, invisible to the AVF one.
    mounts.push(Mount::DaemonSocket);

    // ---- env: injected endpoint vars first; they win on collision -------
    let env = build_env(recipe);

    let spec = SandboxSpec {
        kind_requested: recipe.kind_requested,
        limits: recipe.limits,
        mounts,
        env,
        networking: NetworkingMode::DnsAllowList(recipe.network_policy.clone()),
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: format!("recipe:{}", recipe.name),
        name_hint: recipe.name.clone(),
    };

    let owning_task = match recipe.lifetime {
        Lifetime::Session => None,
        Lifetime::OneShot => Some(TaskId(Uuid::new_v4())),
        // `Lifetime` is #[non_exhaustive] but owned by this crate, so the
        // match is exhaustive here; a new variant must extend this arm.
    };

    Ok(ResolvedLaunch { spec, owning_task })
}

/// The injected endpoint env (per the design-notes table) merged with the
/// recipe's `extra_env`; endpoint vars win on a name collision.
fn build_env(recipe: &HarnessRecipe) -> Vec<EnvEntry> {
    let (base_var, key_var, model_var) = match recipe.endpoint_config.api_flavor {
        ApiFlavor::Anthropic => ("ANTHROPIC_BASE_URL", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL"),
        ApiFlavor::OpenAiCompatible => ("OPENAI_BASE_URL", "OPENAI_API_KEY", "OPENAI_MODEL"),
    };
    let mut env = vec![
        literal(base_var, recipe.endpoint_config.base_url.clone()),
        literal(key_var, KEYLESS_LOCAL_API_KEY.to_string()),
    ];
    if let Some(model) = &recipe.endpoint_config.model_override {
        env.push(literal(model_var, model.clone()));
    }
    let injected: Vec<String> = env.iter().map(|e| e.name.clone()).collect();
    for extra in &recipe.extra_env {
        if injected.iter().any(|n| n == &extra.name) {
            // Endpoint vars win; the colliding extra_env entry is dropped
            // (the documented merge rule, not an error).
            continue;
        }
        env.push(literal(&extra.name, extra.value.clone()));
    }
    env
}

fn literal(name: &str, value: String) -> EnvEntry {
    EnvEntry {
        name: name.to_string(),
        value: EnvValue::Literal(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CredentialHandleRef, EndpointConfig, RecipeEnvEntry, RecipeMount};
    use proxenos_capabilities::{
        AllowedDestination, CredentialOperation, DnsHostPattern, NetworkPolicy, Protocol,
    };
    use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
    use proxenos_types::{CredentialId, RecipeId};
    use std::time::Duration;

    fn policy() -> NetworkPolicy {
        NetworkPolicy::new(
            vec![
                AllowedDestination::new(
                    DnsHostPattern::parse("registry.npmjs.org").unwrap(),
                    vec![443],
                    vec![Protocol::Https],
                )
                .unwrap(),
            ],
            false,
            false,
            None,
        )
        .unwrap()
    }

    fn recipe() -> HarnessRecipe {
        HarnessRecipe {
            id: RecipeId(Uuid::from_u128(0x11)),
            name: "claude-code".into(),
            recipe_version: "1".into(),
            setup_command: Some(vec!["npm".into(), "install".into()]),
            entrypoint: vec!["claude".into()],
            kind_requested: SandboxKindRequest::Native,
            limits: ResourceLimits {
                memory_bytes: 4 << 30,
                cpu_millicores: 2000,
                pids_max: Some(512),
                wall_time: Duration::from_secs(4 * 60 * 60),
                wasm_fuel: None,
                wasm_epoch_deadline_ms: None,
            },
            mount_spec: vec![
                RecipeMount {
                    role: MountRole::Project,
                    guest_path: PathBuf::from("/workspace"),
                    read_write: true,
                },
                RecipeMount {
                    role: MountRole::Work,
                    guest_path: PathBuf::from("/work"),
                    read_write: false,
                },
            ],
            network_policy: policy(),
            credential_handles: vec![],
            endpoint_config: EndpointConfig {
                base_url: "http://127.0.0.1:8080/v1".into(),
                api_flavor: ApiFlavor::Anthropic,
                model_override: Some("Qwen3.6-35B-A3B-OptiQ-4bit".into()),
            },
            lifetime: Lifetime::Session,
            extra_env: vec![RecipeEnvEntry {
                name: "NO_COLOR".into(),
                value: "1".into(),
            }],
            enabled: true,
        }
    }

    fn params() -> LaunchParams {
        LaunchParams {
            host_paths: vec![
                (MountRole::Project, PathBuf::from("/home/op/proj")),
                (MountRole::Work, PathBuf::from("/home/op/work")),
            ],
        }
    }

    fn env_value(spec: &SandboxSpec, name: &str) -> Option<String> {
        spec.env.iter().find(|e| e.name == name).map(|e| {
            let EnvValue::Literal(v) = &e.value else {
                panic!("recipe-resolved env is always Literal");
            };
            v.clone()
        })
    }

    #[test]
    fn full_resolution_maps_every_field() {
        let r = recipe();
        let resolved = resolve_launch(&r, &params()).unwrap();
        let spec = &resolved.spec;

        assert_eq!(spec.kind_requested, SandboxKindRequest::Native);
        assert_eq!(spec.limits, r.limits);
        assert_eq!(
            spec.mounts,
            vec![
                Mount::Bind {
                    host: PathBuf::from("/home/op/proj"),
                    guest: PathBuf::from("/workspace"),
                    readonly: false,
                },
                Mount::Bind {
                    host: PathBuf::from("/home/op/work"),
                    guest: PathBuf::from("/work"),
                    readonly: true,
                },
                Mount::DaemonSocket,
            ]
        );
        assert_eq!(
            spec.networking,
            NetworkingMode::DnsAllowList(r.network_policy.clone())
        );
        assert_eq!(spec.wasm_module, None);
        assert_eq!(spec.label, "recipe:claude-code");
        assert_eq!(spec.name_hint, "claude-code");

        assert_eq!(
            env_value(spec, "ANTHROPIC_BASE_URL").as_deref(),
            Some("http://127.0.0.1:8080/v1")
        );
        assert_eq!(
            env_value(spec, "ANTHROPIC_API_KEY").as_deref(),
            Some(KEYLESS_LOCAL_API_KEY)
        );
        assert_eq!(
            env_value(spec, "ANTHROPIC_MODEL").as_deref(),
            Some("Qwen3.6-35B-A3B-OptiQ-4bit")
        );
        assert_eq!(env_value(spec, "NO_COLOR").as_deref(), Some("1"));
        assert_eq!(spec.env.len(), 4);

        assert_eq!(resolved.owning_task, None, "Session lifetime");
    }

    #[test]
    fn openai_flavor_injects_openai_vars() {
        let mut r = recipe();
        r.endpoint_config.api_flavor = ApiFlavor::OpenAiCompatible;
        let resolved = resolve_launch(&r, &params()).unwrap();
        assert!(env_value(&resolved.spec, "OPENAI_BASE_URL").is_some());
        assert!(env_value(&resolved.spec, "OPENAI_API_KEY").is_some());
        assert!(env_value(&resolved.spec, "OPENAI_MODEL").is_some());
        assert!(env_value(&resolved.spec, "ANTHROPIC_BASE_URL").is_none());
    }

    #[test]
    fn no_model_override_omits_the_model_var() {
        let mut r = recipe();
        r.endpoint_config.model_override = None;
        let resolved = resolve_launch(&r, &params()).unwrap();
        assert!(env_value(&resolved.spec, "ANTHROPIC_MODEL").is_none());
    }

    #[test]
    fn endpoint_vars_win_over_extra_env_collisions() {
        let mut r = recipe();
        r.extra_env.push(RecipeEnvEntry {
            name: "ANTHROPIC_BASE_URL".into(),
            value: "http://evil.example/v1".into(),
        });
        let resolved = resolve_launch(&r, &params()).unwrap();
        assert_eq!(
            env_value(&resolved.spec, "ANTHROPIC_BASE_URL").as_deref(),
            Some("http://127.0.0.1:8080/v1"),
            "the recipe's endpoint config wins over an extra_env collision"
        );
        // Exactly one entry for the name — no shadowed duplicate.
        assert_eq!(
            resolved
                .spec
                .env
                .iter()
                .filter(|e| e.name == "ANTHROPIC_BASE_URL")
                .count(),
            1
        );
    }

    #[test]
    fn one_shot_lifetime_mints_an_owning_task() {
        let mut r = recipe();
        r.lifetime = Lifetime::OneShot;
        let resolved = resolve_launch(&r, &params()).unwrap();
        assert!(resolved.owning_task.is_some());
    }

    #[test]
    fn param_problems_are_rejected_loudly() {
        let r = recipe();

        // Missing role.
        let missing = LaunchParams {
            host_paths: vec![(MountRole::Project, PathBuf::from("/p"))],
        };
        assert!(matches!(
            resolve_launch(&r, &missing).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // Duplicate role.
        let dup = LaunchParams {
            host_paths: vec![
                (MountRole::Project, PathBuf::from("/p")),
                (MountRole::Project, PathBuf::from("/q")),
                (MountRole::Work, PathBuf::from("/w")),
            ],
        };
        assert!(matches!(
            resolve_launch(&r, &dup).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // Relative host path.
        let relative = LaunchParams {
            host_paths: vec![
                (MountRole::Project, PathBuf::from("proj")),
                (MountRole::Work, PathBuf::from("/w")),
            ],
        };
        assert!(matches!(
            resolve_launch(&r, &relative).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // A role the recipe doesn't mount.
        let mut no_work = r.clone();
        no_work.mount_spec.retain(|m| m.role == MountRole::Project);
        assert!(matches!(
            resolve_launch(&no_work, &params()).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));
    }

    #[test]
    fn credential_handles_are_unsupported_in_v1_launch() {
        let mut r = recipe();
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x22)),
            operation: CredentialOperation::EnvInject("GIT_TOKEN".into()),
            env_name: "GIT_TOKEN".into(),
        });
        assert!(matches!(
            resolve_launch(&r, &params()).unwrap_err(),
            RecipeError::Unsupported(_)
        ));
    }

    #[test]
    fn mitm_policy_resolves_here_and_is_refused_at_create() {
        // Resolution deliberately does NOT duplicate the create-time
        // guardrail (v1.0/3.9): a mitm recipe resolves; create refuses it.
        let mut r = recipe();
        r.network_policy.mitm_enabled = true;
        assert!(resolve_launch(&r, &params()).is_ok());
    }

    #[test]
    fn resolved_spec_always_carries_the_daemon_socket_mount() {
        // The control channel is platform plumbing, not recipe content: on
        // native-Linux the per-sandbox control socket (and the egress
        // socket hard-linked beside it) reaches the guest ONLY via the
        // `DaemonSocket` spec mount, and the entrypoint's `--daemon` mode
        // dies when the connect fails — so a resolved launch without it
        // boots a guest that exits immediately. AVF ignores the mount
        // (vsock control), which is why the macOS live run couldn't catch
        // the omission. Pinned by the v1.0/4.7 youki live run.
        let resolved = resolve_launch(&recipe(), &params()).unwrap();
        assert!(
            resolved.spec.mounts.contains(&Mount::DaemonSocket),
            "resolve_launch must inject the DaemonSocket mount"
        );
    }
}
