// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Launch resolution: a stored [`HarnessRecipe`] plus launch-time
//! [`LaunchParams`] → the [`SandboxSpec`] the foundation create path
//! accepts (v1.0/phase-4 milestone 4.3).
//!
//! This is the pure half of `recipe_launch`: no capability engine, no
//! registries, no I/O — so the whole recipe→spec mapping is unit-testable
//! here (every platform × realization combination runs on every CI lane).
//! The kernel's `recipe_launch` (proxenos-kernel) wraps it with the
//! pre-issuance (a `SandboxLifecycle` scoped to the recipe's tier and a
//! `NetworkPolicy` scoped to the recipe's policy, both direct-issued),
//! the create call, the `setup_command` exec, and the `recipe.launched`
//! audit emission.
//!
//! Layering note: resolution deliberately does NOT re-implement gates the
//! create path owns. A recipe whose policy sets `mitm_enabled = true`
//! resolves fine here and is refused by the create-time guardrail
//! (v1.0/3.9) — one enforcement point, never two. The fleet-seat shape
//! rule (gortyn/5.1 P5-1a) is enforced HERE, the recipe path's use door,
//! before `recipe_launch` mints anything. The create core refuses every
//! `.mesh` row on a raw create without judging shape; on the recipe path it
//! re-runs the shape check only to derive the seats its `SshDial` value
//! check needs, keeping it as a fail-closed refusal — a backstop that
//! cannot fire after this resolver.

use crate::error::RecipeError;
use crate::types::{BROKER_BASE_URL, HarnessRecipe, Lifetime, MountRole, endpoint_vars};
use proxenos_sandbox::inference::INFERENCE_GUEST_ADDR;
use proxenos_sandbox::{
    EnvEntry, EnvValue, Mount, NetworkingMode, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
use proxenos_types::TaskId;
use std::path::PathBuf;
use uuid::Uuid;

/// The value injected as the API key for v1's keyless local backends
/// (oMLX runs keyless on loopback; some harnesses refuse to start with
/// the variable unset, so a recognizable placeholder is injected).
/// Recorded verbatim in the audit trail like any literal env value —
/// deliberately not a secret.
pub const KEYLESS_LOCAL_API_KEY: &str = "proxenos-keyless-local";

/// Claude Code's bearer-token variable (see [`build_env`]).
const CLAUDE_CODE_TOKEN_VAR: &str = "ANTHROPIC_AUTH_TOKEN";

/// How a role mount is realized for this launch — decided PER ROLE
/// (byzantion/8.3; per-launch at byzantion/9.5, per-role in the same
/// milestone once the 9p share plane's symlink refusal was measured).
///
/// Computed by [`launch_realization`], defined in this crate and called by
/// both the kernel's launch and the desktop app's launch plan; the CALLER
/// passes the platform, the recipe's requested tier, which host paths the
/// operator supplied, and whether the launch's lifecycle admits
/// `allow_writable_binds` — this crate stays pure and platform-agnostic so
/// every combination is unit-testable on every CI lane. As built
/// (release-readiness harness image): the HARNESS role is [`GuestImage`] on
/// Linux (Firecracker) and on Windows HCS, or
/// [`GuestTmpfs`] there when the lifecycle lacks the axis; the WORKSPACE role
/// on those two is [`HostBind`] when a path is supplied and
/// [`GuestTmpfs`] otherwise. Every other cell — macOS AVF — is [`HostBind`],
/// which AVF realizes as virtio-fs. Where the harness role binds, the kernel supplies an omitted
/// HARNESS path itself — the recipe's managed harness folder
/// (release-readiness `future/0141` B-lite) — so this layer still sees one
/// path per bound role.
///
/// [`GuestImage`]: MountRealization::GuestImage
/// [`GuestTmpfs`]: MountRealization::GuestTmpfs
/// [`HostBind`]: MountRealization::HostBind
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountRealization {
    /// Role mounts bind the caller-supplied host path (the v1.0/phase-4
    /// shape): one host path per declared role, required.
    HostBind,
    /// Role mounts become guest-local tmpfs scratch at the declared
    /// guest path ([`VM_ROLE_TMPFS_SIZE_BYTES`] each) — VM-ephemeral, no
    /// host visibility. The caller selects this arm only when no host
    /// path was supplied (byzantion/9.5), so a host path arriving here is
    /// a caller bug: refused typed, never silently dropped.
    GuestTmpfs,
    /// The HARNESS role becomes the recipe's harness image
    /// ([`LaunchParams::harness_image`], derived by the kernel from the
    /// recipe id, never by the caller) attached as a writable block device
    /// and mounted ext4 by the guest (release-readiness harness image). It
    /// takes no host path: a supplied one is refused, never dropped.
    GuestImage,
}

/// The per-ROLE mount realization (byzantion/9.5 — ADR 0026 decision 6 as
/// amended; release-readiness harness image).
///
/// Parametrized on the platform rather than reading `cfg!`, so every arm —
/// the Linux ones included — unit-tests on every CI lane, and this crate
/// stays cfg-free: the caller passes its own platform. ONE definition for
/// both callers (PR #632 F7, operator ruling 2026-10-13): the kernel's
/// `recipe_launch` decides the launch with it, and the desktop app's launch
/// plan decides which folders to offer and which harness home to show with
/// the SAME function, so the two can never disagree.
///
/// - **Harness**, on Linux `NativeVm` (Firecracker) and Windows HCS (both
///   kinds), is the recipe's harness image when `writable_axis` holds, and
///   guest tmpfs scratch when it does not: the image is keyed per recipe,
///   not per session, so a launch without the axis never mounts it (it could
///   read a sign-in another session left there and plant what a trusted
///   session runs next; the operator's Q6 ruling, 2026-10-19). A supplied
///   harness path is refused on both arms. `recipe_launch` mints its own
///   lifecycle and passes `true`; the `false` rows go live with a non-owner
///   launcher.
/// - **Workspace**, on those two platforms, binds the supplied host
///   path — a 9p share (Firecracker, byzantion/9.3) or a vp9fs share
///   (Windows HCS, byzantion/9.7) — and falls back to guest tmpfs scratch
///   when none is supplied, which is the byzantion/8.3 zero-config launch
///   preserved.
/// - **macOS AVF** joins the Harness arm above once
///   [`proxenos_sandbox::AVF_HARNESS_IMAGE`] is on; it is OFF until the AVF
///   attach's security review (the operator's D3 ruling, 2026-10-20), so
///   AVF's harness binds today. Its workspace binds either way.
/// - **Every other cell binds**: macOS AVF (while its switch is off). There an
///   omitted harness path realizes as the recipe's managed harness folder
///   (release-readiness `future/0141` B-lite, ADR 0026 decision 6 as amended
///   2026-10-13) — the kernel's `managed_harness`.
pub fn launch_realization(
    linux: bool,
    windows: bool,
    kind: SandboxKindRequest,
    role: MountRole,
    path_supplied: bool,
    writable_axis: bool,
) -> MountRealization {
    realization_with_avf_image(
        proxenos_sandbox::AVF_HARNESS_IMAGE,
        linux,
        windows,
        kind,
        role,
        path_supplied,
        writable_axis,
    )
}

/// [`launch_realization`] with the AVF switch as an argument, so the macOS
/// image row is pinned in both positions while the product's switch
/// ([`proxenos_sandbox::AVF_HARNESS_IMAGE`]) is off.
fn realization_with_avf_image(
    avf_image: bool,
    linux: bool,
    windows: bool,
    kind: SandboxKindRequest,
    role: MountRole,
    path_supplied: bool,
    writable_axis: bool,
) -> MountRealization {
    let vm_kind = kind == SandboxKindRequest::NativeVm;
    let macos = !linux && !windows;
    // The tiers that attach a harness image: Firecracker, HCS and, once its
    // switch is on, macOS AVF.
    let image_tier = vm_kind && (linux || windows || (macos && avf_image));
    // The read-only-root VM cells whose workspace may be scratch.
    let split_tier = vm_kind && (linux || windows);
    match role {
        MountRole::Harness if image_tier && writable_axis => MountRealization::GuestImage,
        MountRole::Harness if image_tier => MountRealization::GuestTmpfs,
        // Workspace, and any role added later: share when asked to, scratch
        // otherwise. A future role that needs the harness's persistence
        // joins Harness above rather than silently landing on a share.
        _ if !split_tier => MountRealization::HostBind,
        _ if path_supplied => MountRealization::HostBind,
        _ => MountRealization::GuestTmpfs,
    }
}

/// Per-role tmpfs cap under [`MountRealization::GuestTmpfs`]: 1 GiB.
/// A tmpfs cap is a ceiling, not an allocation (pages are RAM-backed on
/// demand), sized against the seeded recipes' 4 GiB guest memory limit —
/// two role mounts leave half the guest for the harness itself.
pub const VM_ROLE_TMPFS_SIZE_BYTES: u64 = 1 << 30;

/// Launch-time arguments: one host path per [`MountRole`] the recipe's
/// `mount_spec` uses. The recipe stores mount *structure* only — the
/// project directory (and any other host path) is supplied here, never
/// persisted.
#[derive(Debug, Clone, Default)]
pub struct LaunchParams {
    /// `(role, host path)` pairs, matched against each role's realization.
    /// A role the caller realizes as [`MountRealization::HostBind`] needs
    /// exactly one entry; a role realized as
    /// [`MountRealization::GuestTmpfs`] must have NONE. Duplicate, missing,
    /// non-absolute, undeclared, and supplied-for-a-scratch-role are all
    /// rejected (loud beats silent — a dropped path means the operator's
    /// directory silently fails to appear in the sandbox).
    pub host_paths: Vec<(MountRole, PathBuf)>,
    /// The recipe's harness image, set by the kernel from the recipe id
    /// (never by a caller) on a launch whose harness role is
    /// [`MountRealization::GuestImage`]; required there, ignored elsewhere.
    pub harness_image: Option<PathBuf>,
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
    /// The fleet seats the recipe's policy declares — canonical,
    /// deduplicated, sorted — exactly as the shape rule returned them
    /// (gortyn/5.1 P5-1a). Empty for a recipe that declares none. The
    /// kernel gates the launch on the seat's posture and pre-issues one
    /// `SshDial` for exactly these (P5-13, P5-1b).
    pub fleet_seats: Vec<String>,
}

/// Resolve `recipe` + `params` into a [`SandboxSpec`].
///
/// - **Mounts**: `realization` is consulted PER ROLE (byzantion/9.5), so a
///   single launch may mix the two arms. A [`MountRealization::HostBind`]
///   role binds the host path supplied for it, read-only unless the recipe
///   marked it `read_write`; a [`MountRealization::GuestTmpfs`] role
///   becomes guest-local tmpfs scratch at its `guest_path` and accepts no
///   host path. The Firecracker tier uses exactly that mix: a shared
///   workspace beside a scratch harness.
/// - **Env**: the endpoint vars for the recipe's [`ApiFlavor`](crate::ApiFlavor)
///   are injected first and WIN on a name collision with `extra_env` (the
///   design-notes merge rule); non-colliding `extra_env` entries follow.
/// - **Networking**: `DnsAllowList(recipe.network_policy)` — the recipe's
///   policy is the single source for both launches and tag-60.
/// - **`credential_handles`** (v1.0/phase-5): the pure half frees the
///   **credential slot** — `build_env` strips the keyless API-key placeholder
///   (and any colliding `extra_env` literal) for each declared handle's
///   `env_name`, so the `EnvValue::Credential` entry the kernel's
///   `recipe_launch` appends (after issuing the handle) is that var's sole
///   source. A handle targeting an endpoint-controlled `*_BASE_URL` / `*_MODEL`
///   var is rejected by `recipe.validate()`.
pub fn resolve_launch(
    recipe: &HarnessRecipe,
    params: &LaunchParams,
    realization: impl Fn(MountRole) -> MountRealization,
) -> Result<ResolvedLaunch, RecipeError> {
    // Defense in depth: the registry validates at write time, but a
    // resolution input may be hand-built (tests, future in-memory paths).
    // validate() also enforces the credential-handle rules (no protected-var
    // target, no duplicate env_name).
    recipe.validate()?;
    // The guest-path rules' USE door, for the same reason as the shape rule
    // below: a row stored before the rules decodes, and is refused here,
    // before `recipe_launch` mints anything.
    recipe.check_guest_mount_paths()?;
    // gortyn/5.1 P5-1a: the USE door for the fleet-seat shape rule. Not a
    // re-check of a writer's work — a row stored before the rule existed
    // decodes and lists (decode never runs it), and this is where it is
    // refused, before `recipe_launch` mints anything.
    let fleet_seats = recipe.network_policy.check_mesh_shape()?;

    // ---- params ↔ mount_spec reconciliation (loud, never silent) --------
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
        let supplied = params
            .host_paths
            .iter()
            .find(|(role, _)| *role == m.role)
            .map(|(_, p)| p.clone());
        match realization(m.role) {
            MountRealization::HostBind => {
                let host = supplied.ok_or(RecipeError::InvalidLaunchParams(
                    "no host path supplied for a mount role the recipe uses",
                ))?;
                mounts.push(Mount::Bind {
                    host,
                    guest: m.guest_path.clone(),
                    readonly: !m.read_write,
                });
            }
            MountRealization::GuestTmpfs => {
                // A path supplied for a role the caller realizes as scratch is
                // refused, never silently dropped — the operator's directory
                // would otherwise vanish without a trace. On the Firecracker
                // tier this is how a `--harness` path is turned away
                // (byzantion/9.5): that role is scratch there whatever the
                // caller passes.
                if supplied.is_some() {
                    return Err(RecipeError::InvalidLaunchParams(
                        "host path supplied for a mount role realized as guest \
                         tmpfs scratch; that role takes no host path on this \
                         tier (ADR 0026 decision 6, amended at byzantion/9.5)",
                    ));
                }
                // `Mount::Tmpfs` has no read-only arm, so realizing an ro
                // role as tmpfs would silently widen it to writable (and
                // put it in the FC landlock RW set). No seed declares one;
                // refuse rather than widen. (The HostBind arm has its own
                // RO semantics — ADR 0026 decision 5: the host refuses the
                // writes, on every tier.)
                if !m.read_write {
                    return Err(RecipeError::InvalidLaunchParams(
                        "a read-only role mount cannot be realized as guest \
                         tmpfs scratch (ADR 0026 decision 6)",
                    ));
                }
                mounts.push(Mount::Tmpfs {
                    guest: m.guest_path.clone(),
                    size_bytes: VM_ROLE_TMPFS_SIZE_BYTES,
                });
            }
            MountRealization::GuestImage => {
                // One form per tier (ADR 0026 decision 6 as amended for the
                // harness image): a supplied harness path is refused, never
                // dropped, exactly as under GuestTmpfs.
                if supplied.is_some() {
                    return Err(RecipeError::InvalidLaunchParams(
                        "host path supplied for the harness role on a tier where it is \
                         the recipe's harness image; that role takes no host path on \
                         this tier (ADR 0026 decision 6, as amended for the harness image)",
                    ));
                }
                if m.role != MountRole::Harness {
                    return Err(RecipeError::InvalidLaunchParams(
                        "only the harness role can be realized as the recipe's harness image",
                    ));
                }
                // An image mounted read-only would still be the recipe's
                // shared harness data; no seed declares one, so refuse
                // rather than guess, as under GuestTmpfs.
                if !m.read_write {
                    return Err(RecipeError::InvalidLaunchParams(
                        "a read-only harness role cannot be realized as the recipe's \
                         harness image (ADR 0026 decision 6)",
                    ));
                }
                let image =
                    params
                        .harness_image
                        .clone()
                        .ok_or(RecipeError::InvalidLaunchParams(
                            "the harness role is the recipe's harness image on this tier, \
                         but the launch has no image location",
                        ))?;
                mounts.push(Mount::HarnessImage {
                    image,
                    guest: m.guest_path.clone(),
                });
            }
        }
    }
    // The control channel is the platform's, not the recipe author's: a
    // recipe never declares it. No backend mounts anything for it: control
    // rides vsock on every tier.
    mounts.push(Mount::DaemonSocket);
    if recipe.agent_brokering {
        // gortyn/4.3: the resolver carries the recipe's declared forward
        // TARGET and leaves both capability ids unresolved — `recipe_launch`
        // pre-issues tag 28 and, when a target is named, tag 29{[target]},
        // and installs the ids before create. A create still refuses an
        // unresolved directive.
        mounts.push(Mount::AgentSocket {
            capability_id: None,
            forward_target_device_uuid: recipe.agent_forward_target.clone(),
            forward_capability_id: None,
        });
    }
    // The inference channel (v1.0/phase-7) is likewise platform plumbing,
    // injected iff the recipe targets the broker — the channel exists iff
    // the recipe asked for brokered inference (the fix-#6 placement
    // extended). The backends realize it (the third per-VM vsock listener)
    // and inject the env that starts the in-guest pump.
    if recipe.endpoint_config.base_url.trim() == BROKER_BASE_URL {
        mounts.push(Mount::InferenceSocket);
    }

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
        recipe_id: recipe.id.0.to_string(),
        recipe_content_hash: crate::content_hash(recipe)?,
        name_hint: recipe.name.clone(),
    };

    let owning_task = match recipe.lifetime {
        Lifetime::Session => None,
        Lifetime::OneShot => Some(TaskId(Uuid::new_v4())),
        // `Lifetime` is #[non_exhaustive] but owned by this crate, so the
        // match is exhaustive here; a new variant must extend this arm.
    };

    Ok(ResolvedLaunch {
        spec,
        owning_task,
        fleet_seats,
    })
}

/// The injected endpoint env (per the design-notes table) merged with the
/// recipe's `extra_env`, then with the **credential slot** freed for any
/// declared `credential_handles`.
///
/// Env precedence per name: `credential_handles` > endpoint placeholder >
/// `extra_env`. The api-key var is seeded with a keyless placeholder (Claude
/// Code requires the var to exist even against the local endpoint); a declared
/// credential replaces it. A real key in `extra_env` deliberately CANNOT win
/// past the placeholder — a literal key would be plaintext in the recipe row
/// and every `recipe get` dump, so forcing keys through the broker is the point
/// of this phase. `*_BASE_URL` / `*_MODEL` stay endpoint-controlled
/// (`validate()` rejects a credential targeting them).
///
/// A keyless brokered launch of the Anthropic flavor also gets the placeholder
/// as Claude Code's bearer token: with it, interactive `claude` skips its
/// first-run check of Anthropic's hosts, which the sandbox cannot reach. It is
/// no secret, and the endpoint strips it at ingress. A launch never puts it
/// beside a real key: Claude Code may use the token instead of the key.
fn build_env(recipe: &HarnessRecipe) -> Vec<EnvEntry> {
    let (base_var, key_var, model_var) = endpoint_vars(recipe.endpoint_config.api_flavor);
    // The broker sentinel is TRANSLATED here, per flavor, to the in-guest
    // loopback address of the agent's inference pump — with the flavor's
    // `/v1`-suffix convention applied: the Anthropic SDK appends `/v1/...`
    // itself (a host root), OpenAI clients expect the `/v1` base. The 4.7
    // rule — translate per flavor, never concatenate a suffix onto a stored
    // URL — at its fourth site (the two adapter probes, 7.2's dispatch
    // `inference_url`, and this one).
    let brokered = recipe.endpoint_config.base_url.trim() == BROKER_BASE_URL;
    let base_url = if brokered {
        match recipe.endpoint_config.api_flavor {
            crate::types::ApiFlavor::Anthropic => format!("http://{INFERENCE_GUEST_ADDR}"),
            crate::types::ApiFlavor::OpenAiCompatible => {
                format!("http://{INFERENCE_GUEST_ADDR}/v1")
            }
        }
    } else {
        recipe.endpoint_config.base_url.clone()
    };
    let mut env = vec![
        literal(base_var, base_url),
        literal(key_var, KEYLESS_LOCAL_API_KEY.to_string()),
    ];
    if let Some(model) = &recipe.endpoint_config.model_override {
        env.push(literal(model_var, model.clone()));
    }
    let injected: Vec<String> = env.iter().map(|e| e.name.clone()).collect();
    for extra in &recipe.extra_env {
        if injected.iter().any(|n| n == &extra.name) {
            // Endpoint vars win; the colliding extra_env entry is dropped
            // (the documented merge rule, not an error). For the api-key var
            // this is load-bearing: a literal key in extra_env must NOT survive
            // — real keys go through the broker, not a plaintext recipe row.
            continue;
        }
        env.push(literal(&extra.name, extra.value.clone()));
    }
    // Only a credential for the KEY var switches the token off, and here the
    // owner's own `extra_env` value wins, unlike for the key var.
    let has_key = recipe
        .credential_handles
        .iter()
        .any(|c| c.env_name == key_var);
    if recipe.endpoint_config.api_flavor == crate::types::ApiFlavor::Anthropic
        && brokered
        && !has_key
        && !env.iter().any(|e| e.name == CLAUDE_CODE_TOKEN_VAR)
    {
        env.push(literal(
            CLAUDE_CODE_TOKEN_VAR,
            KEYLESS_LOCAL_API_KEY.to_string(),
        ));
    }
    // Free the credential slot: drop any literal a credential_handle will fill
    // (a keyless placeholder, or a colliding extra_env literal) so the
    // EnvValue::Credential entry recipe_launch appends is the var's sole source.
    // *_BASE_URL / *_MODEL can never be claimed here (validate() rejects a
    // credential targeting them), so of the injected vars this only ever frees
    // the api-key slot and the bearer token.
    env.retain(|e| {
        !recipe
            .credential_handles
            .iter()
            .any(|c| c.env_name == e.name)
    });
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
    use crate::types::{
        ApiFlavor, CredentialHandleRef, EndpointConfig, RecipeEnvEntry, RecipeMount,
    };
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
            kind_requested: SandboxKindRequest::NativeVm,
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
                    role: MountRole::Workspace,
                    guest_path: PathBuf::from("/workspace"),
                    read_write: true,
                },
                RecipeMount {
                    role: MountRole::Harness,
                    guest_path: PathBuf::from("/harness"),
                    read_write: false,
                },
            ],
            network_policy: policy(),
            agent_brokering: false,
            agent_forward_target: None,
            agent_approval: proxenos_capabilities::AgentApproval::Deny,
            agent_instructions: None,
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

    /// Platform-absolute fixture path: unix keeps the literal; Windows
    /// prefixes a drive letter (a unix-style "/p" is not absolute there,
    /// and resolve_launch validates host-path absoluteness).
    fn abs(p: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:{}", p.replace('/', "\\")))
        } else {
            PathBuf::from(p)
        }
    }

    fn params() -> LaunchParams {
        LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, abs("/home/op/proj")),
                (MountRole::Harness, abs("/home/op/work")),
            ],
            harness_image: None,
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
    fn agent_opt_in_is_explicit_and_committed_to_the_launch_recipe_hash() {
        let mut r = recipe();
        assert!(!r.agent_brokering);
        let ordinary = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(
            !ordinary
                .spec
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::AgentSocket { .. }))
        );
        assert_eq!(
            ordinary.spec.recipe_content_hash,
            crate::content_hash(&r).unwrap()
        );
        r.agent_brokering = true;
        let opted_in = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(opted_in.spec.mounts.contains(&Mount::AgentSocket {
            capability_id: None,
            forward_target_device_uuid: None,
            forward_capability_id: None,
        }));
        assert_ne!(
            ordinary.spec.recipe_content_hash,
            opted_in.spec.recipe_content_hash
        );
        assert_eq!(
            opted_in.spec.recipe_content_hash,
            crate::content_hash(&r).unwrap()
        );
        let decoded =
            crate::codec::decode_recipe(&crate::codec::encode_recipe(&r).unwrap()).unwrap();
        assert!(decoded.agent_brokering);
        assert_eq!(
            crate::content_hash(&decoded).unwrap(),
            opted_in.spec.recipe_content_hash
        );
        r.extra_env.push(RecipeEnvEntry {
            name: "SSH_AUTH_SOCK".into(),
            value: "/unmediated.sock".into(),
        });
        assert!(r.validate().is_err());
        r.agent_brokering = false;
        assert!(
            r.validate().is_ok(),
            "existing recipes keep their environment semantics"
        );
    }

    /// gortyn/4.3 (P4-33): the resolver carries the recipe's declared forward
    /// TARGET onto the mount and leaves both capability ids unresolved — that
    /// is `recipe_launch`'s job, and a create refuses an unresolved directive.
    /// The target is also committed to the launch hash, like the opt-in.
    #[test]
    fn a_forward_target_reaches_the_mount_unresolved_and_enters_the_launch_hash() {
        const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let mut r = recipe();
        r.agent_brokering = true;
        let local = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();

        r.agent_forward_target = Some(TARGET.into());
        r.validate().expect("a target with brokering is valid");
        let forwarding = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(
            forwarding.spec.mounts.contains(&Mount::AgentSocket {
                capability_id: None,
                forward_target_device_uuid: Some(TARGET.into()),
                forward_capability_id: None,
            }),
            "mounts: {:?}",
            forwarding.spec.mounts
        );
        assert_ne!(
            local.spec.recipe_content_hash, forwarding.spec.recipe_content_hash,
            "the target is recipe content, so it moves the launch hash"
        );
        assert_eq!(
            forwarding.spec.recipe_content_hash,
            crate::content_hash(&r).unwrap()
        );
    }

    #[test]
    fn full_resolution_maps_every_field() {
        let r = recipe();
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        let spec = &resolved.spec;

        assert_eq!(spec.kind_requested, SandboxKindRequest::NativeVm);
        assert_eq!(spec.limits, r.limits);
        assert_eq!(
            spec.mounts,
            vec![
                Mount::Bind {
                    host: abs("/home/op/proj"),
                    guest: PathBuf::from("/workspace"),
                    readonly: false,
                },
                Mount::Bind {
                    host: abs("/home/op/work"),
                    guest: PathBuf::from("/harness"),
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
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(env_value(&resolved.spec, "OPENAI_BASE_URL").is_some());
        assert!(env_value(&resolved.spec, "OPENAI_API_KEY").is_some());
        assert!(env_value(&resolved.spec, "OPENAI_MODEL").is_some());
        assert!(env_value(&resolved.spec, "ANTHROPIC_BASE_URL").is_none());
    }

    #[test]
    fn no_model_override_omits_the_model_var() {
        let mut r = recipe();
        r.endpoint_config.model_override = None;
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(env_value(&resolved.spec, "ANTHROPIC_MODEL").is_none());
    }

    #[test]
    fn endpoint_vars_win_over_extra_env_collisions() {
        let mut r = recipe();
        r.extra_env.push(RecipeEnvEntry {
            name: "ANTHROPIC_BASE_URL".into(),
            value: "http://evil.example/v1".into(),
        });
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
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
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(resolved.owning_task.is_some());
    }

    #[test]
    fn param_problems_are_rejected_loudly() {
        let r = recipe();

        // Missing role.
        let missing = LaunchParams {
            host_paths: vec![(MountRole::Workspace, abs("/p"))],
            harness_image: None,
        };
        assert!(matches!(
            resolve_launch(&r, &missing, |_| MountRealization::HostBind).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // Duplicate role.
        let dup = LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, abs("/p")),
                (MountRole::Workspace, abs("/q")),
                (MountRole::Harness, abs("/w")),
            ],
            harness_image: None,
        };
        assert!(matches!(
            resolve_launch(&r, &dup, |_| MountRealization::HostBind).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // Relative host path.
        let relative = LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, PathBuf::from("proj")),
                (MountRole::Harness, abs("/w")),
            ],
            harness_image: None,
        };
        assert!(matches!(
            resolve_launch(&r, &relative, |_| MountRealization::HostBind).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));

        // A role the recipe doesn't mount.
        let mut no_work = r.clone();
        no_work
            .mount_spec
            .retain(|m| m.role == MountRole::Workspace);
        assert!(matches!(
            resolve_launch(&no_work, &params(), |_| MountRealization::HostBind).unwrap_err(),
            RecipeError::InvalidLaunchParams(_)
        ));
    }

    /// (corner a) A credential handle for the flavor's api-key var frees the
    /// credential slot: the keyless placeholder is stripped, so the resolved
    /// spec carries NO `ANTHROPIC_API_KEY` literal (the kernel's `recipe_launch`
    /// appends the `EnvValue::Credential` entry — see the kernel integration
    /// test). Assert the placeholder is GONE, not merely that a credential entry
    /// would be present.
    #[test]
    fn credential_for_the_api_key_var_strips_the_keyless_placeholder() {
        let mut r = recipe();
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x22)),
            operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
            env_name: "ANTHROPIC_API_KEY".into(),
        });
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        // The slot is freed: no api-key literal, and the placeholder is absent.
        assert!(
            !resolved
                .spec
                .env
                .iter()
                .any(|e| e.name == "ANTHROPIC_API_KEY"),
            "the keyless placeholder must be stripped so the credential entry is the sole source"
        );
        assert!(
            !resolved.spec.env.iter().any(|e| matches!(
                &e.value,
                EnvValue::Literal(v) if v == KEYLESS_LOCAL_API_KEY
            )),
            "the placeholder string must not survive anywhere in the resolved env"
        );
        // The endpoint-controlled vars are untouched.
        assert!(
            resolved
                .spec
                .env
                .iter()
                .any(|e| e.name == "ANTHROPIC_BASE_URL")
        );
    }

    /// The keyless bearer token: every condition of `build_env` has the row that
    /// only it decides. A row lists every literal of that name, so a second one
    /// beside the owner's shows.
    #[test]
    fn the_keyless_bearer_token_is_only_in_a_keyless_brokered_anthropic_launch() {
        const TOKEN: &str = "ANTHROPIC_AUTH_TOKEN";
        const KEY: &str = "ANTHROPIC_API_KEY";
        #[derive(Clone, Copy)]
        struct Row {
            name: &'static str,
            base_url: &'static str,
            flavor: ApiFlavor,
            /// The variable that a credential fills.
            credential: Option<&'static str>,
            /// The token's value in `extra_env`.
            typed: Option<&'static str>,
            wanted: &'static [&'static str],
        }
        let keyless = Row {
            name: "keyless",
            base_url: BROKER_BASE_URL,
            flavor: ApiFlavor::Anthropic,
            credential: None,
            typed: None,
            wanted: &[KEYLESS_LOCAL_API_KEY],
        };
        let rows = [
            keyless,
            Row {
                name: "spaces around the address",
                base_url: " proxenos://broker ",
                ..keyless
            },
            Row {
                name: "a credential for something else",
                credential: Some("GH_TOKEN"),
                ..keyless
            },
            Row {
                name: "a real key",
                credential: Some(KEY),
                wanted: &[],
                ..keyless
            },
            Row {
                name: "a direct address",
                base_url: "https://api.anthropic.com",
                wanted: &[],
                ..keyless
            },
            Row {
                name: "the OpenAI flavor",
                flavor: ApiFlavor::OpenAiCompatible,
                wanted: &[],
                ..keyless
            },
            Row {
                name: "the owner's token",
                typed: Some("mine"),
                wanted: &["mine"],
                ..keyless
            },
            Row {
                name: "the owner's token and a real key",
                credential: Some(KEY),
                typed: Some("mine"),
                wanted: &["mine"],
                ..keyless
            },
            Row {
                name: "a credential for the token itself",
                credential: Some(TOKEN),
                wanted: &[],
                ..keyless
            },
        ];
        for row in rows {
            let mut r = recipe();
            r.endpoint_config.base_url = row.base_url.into();
            r.endpoint_config.api_flavor = row.flavor;
            if let Some(var) = row.credential {
                r.credential_handles.push(CredentialHandleRef {
                    credential_id: CredentialId(Uuid::from_u128(0x22)),
                    operation: CredentialOperation::EnvInject(var.into()),
                    env_name: var.into(),
                });
            }
            if let Some(value) = row.typed {
                r.extra_env.push(RecipeEnvEntry {
                    name: TOKEN.into(),
                    value: value.into(),
                });
            }
            let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
            let tokens: Vec<&str> = resolved
                .spec
                .env
                .iter()
                .filter(|e| e.name == TOKEN)
                .map(|e| match &e.value {
                    EnvValue::Literal(v) => v.as_str(),
                    other => panic!("{}: not a literal: {other:?}", row.name),
                })
                .collect();
            assert_eq!(tokens, row.wanted, "{}", row.name);
        }
    }

    /// (corner b) A credential handle targeting an endpoint-controlled var is a
    /// launch error — a silently dropped secret is far worse than a loud error.
    #[test]
    fn credential_targeting_a_protected_var_is_an_error() {
        for protected in ["ANTHROPIC_BASE_URL", "ANTHROPIC_MODEL"] {
            let mut r = recipe();
            r.credential_handles.push(CredentialHandleRef {
                credential_id: CredentialId(Uuid::from_u128(0x22)),
                operation: CredentialOperation::EnvInject(protected.into()),
                env_name: protected.into(),
            });
            assert!(
                matches!(
                    resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap_err(),
                    RecipeError::InvalidDescriptor(_)
                ),
                "a credential targeting {protected} must be rejected"
            );
        }
    }

    /// (corner c) Two handles naming the same env var is ambiguous intent
    /// between two secrets — a launch error.
    #[test]
    fn duplicate_credential_env_names_are_an_error() {
        let mut r = recipe();
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x22)),
            operation: CredentialOperation::EnvInject("GH_TOKEN".into()),
            env_name: "GH_TOKEN".into(),
        });
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x23)),
            operation: CredentialOperation::EnvInject("GH_TOKEN".into()),
            env_name: "GH_TOKEN".into(),
        });
        assert!(matches!(
            resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap_err(),
            RecipeError::InvalidDescriptor(_)
        ));
    }

    /// (corner d) An `extra_env` literal for the flavor's api-key var loses to
    /// the keyless placeholder (no credential declared) — a literal key can
    /// never carry past the placeholder, which is what forces real keys through
    /// the broker.
    #[test]
    fn extra_env_cannot_override_the_api_key_placeholder() {
        let mut r = recipe();
        r.extra_env.push(RecipeEnvEntry {
            name: "ANTHROPIC_API_KEY".into(),
            value: "sk-ant-should-be-dropped".into(),
        });
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        let key = resolved
            .spec
            .env
            .iter()
            .find(|e| e.name == "ANTHROPIC_API_KEY")
            .expect("the placeholder remains for a keyless recipe");
        assert!(
            matches!(&key.value, EnvValue::Literal(v) if v == KEYLESS_LOCAL_API_KEY),
            "the extra_env literal must lose to the placeholder"
        );
    }

    /// A credential handle for a non-flavor var (e.g. a GitHub token) frees its
    /// own slot without disturbing the endpoint vars.
    #[test]
    fn credential_for_an_arbitrary_var_frees_only_its_slot() {
        let mut r = recipe();
        // Seed an extra_env literal the credential will then claim.
        r.extra_env.push(RecipeEnvEntry {
            name: "GH_TOKEN".into(),
            value: "placeholder".into(),
        });
        r.credential_handles.push(CredentialHandleRef {
            credential_id: CredentialId(Uuid::from_u128(0x22)),
            operation: CredentialOperation::EnvInject("GH_TOKEN".into()),
            env_name: "GH_TOKEN".into(),
        });
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        // The colliding extra_env literal is stripped (credential > extra_env).
        assert!(
            !resolved.spec.env.iter().any(|e| e.name == "GH_TOKEN"),
            "the credential claims the slot; the extra_env literal is dropped"
        );
        // The api-key placeholder (no credential targets it) survives.
        assert!(resolved.spec.env.iter().any(|e| matches!(
            &e.value,
            EnvValue::Literal(v) if v == KEYLESS_LOCAL_API_KEY
        )));
    }

    /// gortyn/5.1 P5-1a: `resolve_launch` is the shape rule's use door on
    /// the recipe path. A pre-rule `*.mesh` row (one no writer door can
    /// store any more, but a stored one still decodes) is refused here —
    /// the kernel's `recipe_launch` calls this before it mints anything —
    /// while a well-formed seat resolves.
    #[test]
    fn a_malformed_seat_is_refused_at_resolution_and_a_well_formed_one_resolves() {
        let seat = |host: &str, ports: Vec<u16>| {
            let mut r = recipe();
            r.network_policy.allowed_destinations.push(
                AllowedDestination::new(
                    DnsHostPattern::parse(host).unwrap(),
                    ports,
                    vec![Protocol::Ssh],
                )
                .unwrap(),
            );
            r
        };
        for legacy in [
            seat("*.mesh", vec![]),
            seat("c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh", vec![2222]),
        ] {
            let err = resolve_launch(&legacy, &params(), |_| MountRealization::HostBind)
                .expect_err("a malformed seat never resolves");
            assert!(
                matches!(
                    err,
                    RecipeError::Policy(
                        proxenos_capabilities::CapabilityError::InvalidNetworkPolicy(_)
                    )
                ),
                "{err}"
            );
        }
        let good = seat("c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh", vec![]);
        assert!(resolve_launch(&good, &params(), |_| MountRealization::HostBind).is_ok());
    }

    #[test]
    fn mitm_policy_resolves_here_and_is_refused_at_create() {
        // Resolution deliberately does NOT duplicate the create-time
        // guardrail (v1.0/3.9): a mitm recipe resolves; create refuses it.
        let mut r = recipe();
        r.network_policy.mitm_enabled = true;
        assert!(resolve_launch(&r, &params(), |_| MountRealization::HostBind).is_ok());
    }

    /// (v1.0/7.4) The broker sentinel translates per flavor — the
    /// `/v1`-suffix convention's fourth site: anthropic gets the host root
    /// (the SDK appends `/v1/...`), openai gets the `/v1` base. And the
    /// translation is the env's ONLY base-url source — the sentinel string
    /// itself never reaches the guest.
    #[test]
    fn broker_sentinel_translates_per_flavor() {
        let mut r = recipe();
        r.endpoint_config.base_url = BROKER_BASE_URL.into();
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert_eq!(
            env_value(&resolved.spec, "ANTHROPIC_BASE_URL").as_deref(),
            Some(format!("http://{INFERENCE_GUEST_ADDR}").as_str()),
            "anthropic flavor: host root, no /v1"
        );

        r.endpoint_config.api_flavor = ApiFlavor::OpenAiCompatible;
        let resolved = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert_eq!(
            env_value(&resolved.spec, "OPENAI_BASE_URL").as_deref(),
            Some(format!("http://{INFERENCE_GUEST_ADDR}/v1").as_str()),
            "openai flavor: /v1 base"
        );
        assert!(
            !resolved.spec.env.iter().any(|e| matches!(
                &e.value,
                EnvValue::Literal(v) if v.contains("proxenos://")
            )),
            "the sentinel never reaches the guest env"
        );
    }

    /// (v1.0/7.4) The inference channel exists iff the recipe targets the
    /// broker: the spec directive is injected for the sentinel and absent
    /// otherwise — platform plumbing, never recipe content (fix-#6
    /// extended).
    #[test]
    fn inference_socket_mount_iff_broker_targeted() {
        let direct = resolve_launch(&recipe(), &params(), |_| MountRealization::HostBind).unwrap();
        assert!(
            !direct.spec.mounts.contains(&Mount::InferenceSocket),
            "a direct-endpoint recipe gets no inference channel"
        );

        let mut r = recipe();
        r.endpoint_config.base_url = BROKER_BASE_URL.into();
        let brokered = resolve_launch(&r, &params(), |_| MountRealization::HostBind).unwrap();
        assert!(
            brokered.spec.mounts.contains(&Mount::InferenceSocket),
            "a broker-targeted recipe gets the inference channel directive"
        );
        assert!(
            brokered.spec.mounts.contains(&Mount::DaemonSocket),
            "the control mount is still present (the channel rides its dir bind on Linux)"
        );
    }

    #[test]
    fn resolved_spec_always_carries_the_daemon_socket_mount() {
        // The control channel is platform plumbing, not recipe content: the
        // resolved spec names it whatever the recipe says.
        let resolved =
            resolve_launch(&recipe(), &params(), |_| MountRealization::HostBind).unwrap();
        assert!(
            resolved.spec.mounts.contains(&Mount::DaemonSocket),
            "resolve_launch must inject the DaemonSocket mount"
        );
    }

    // ---- GuestTmpfs realization (byzantion/8.3; the arm a Linux micro-VM
    // launch takes when it supplies no host paths — byzantion/9.5) --------

    /// The test recipe with every role mount writable and the VM floor
    /// requested — the seeded brokered shape after the 8.3 flip.
    fn vm_recipe() -> HarnessRecipe {
        let mut r = recipe();
        r.kind_requested = SandboxKindRequest::NativeVm;
        for m in &mut r.mount_spec {
            m.read_write = true;
        }
        r
    }

    #[test]
    fn guest_tmpfs_realizes_role_mounts_as_tmpfs() {
        let resolved = resolve_launch(&vm_recipe(), &LaunchParams::default(), |_| {
            MountRealization::GuestTmpfs
        })
        .unwrap();
        for guest in ["/workspace", "/harness"] {
            assert!(
                resolved.spec.mounts.contains(&Mount::Tmpfs {
                    guest: PathBuf::from(guest),
                    size_bytes: VM_ROLE_TMPFS_SIZE_BYTES,
                }),
                "role mount {guest} must realize as guest tmpfs"
            );
        }
        // No Bind sneaks in, and the platform plumbing is unchanged.
        assert!(
            !resolved
                .spec
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::Bind { .. })),
            "GuestTmpfs must produce no Bind mounts"
        );
        assert!(resolved.spec.mounts.contains(&Mount::DaemonSocket));
        assert_eq!(resolved.spec.kind_requested, SandboxKindRequest::NativeVm);
    }

    #[test]
    fn guest_tmpfs_refuses_a_supplied_host_path() {
        // A host path for a tmpfs-realized role is refused, never
        // silently dropped — the operator's directory would otherwise
        // vanish without a trace. As of byzantion/9.5 the kernel never
        // picks this arm with paths in hand (they take HostBind), so this
        // pins the pure layer's defense-in-depth against a caller bug.
        let one_path = LaunchParams {
            host_paths: vec![(MountRole::Workspace, abs("/home/op/proj"))],
            harness_image: None,
        };
        let err =
            resolve_launch(&vm_recipe(), &one_path, |_| MountRealization::GuestTmpfs).unwrap_err();
        let RecipeError::InvalidLaunchParams(msg) = err else {
            panic!("expected InvalidLaunchParams, got {err:?}");
        };
        assert!(
            msg.contains("ADR 0026"),
            "the refusal names the governing decision (got: {msg})"
        );
    }

    #[test]
    fn guest_tmpfs_refuses_a_read_only_role_mount() {
        // `Mount::Tmpfs` has no read-only arm; realizing an ro role as
        // tmpfs would silently widen it to writable. The base test
        // recipe's Harness mount is ro — exactly this case.
        let mut r = recipe();
        r.kind_requested = SandboxKindRequest::NativeVm;
        let err = resolve_launch(&r, &LaunchParams::default(), |_| {
            MountRealization::GuestTmpfs
        })
        .unwrap_err();
        assert!(
            matches!(err, RecipeError::InvalidLaunchParams(m) if m.contains("read-only")),
            "an ro role mount must refuse under GuestTmpfs, got {err:?}"
        );
    }

    /// byzantion/9.5: the Firecracker shape — workspace binds its supplied
    /// path while harness stays guest scratch in the SAME launch. This is
    /// the mixed realization the per-role signature exists for; before it,
    /// a launch was all-bind or all-tmpfs and this shape was unreachable.
    #[test]
    fn mixed_realization_binds_one_role_and_scratches_the_other() {
        let params = LaunchParams {
            host_paths: vec![(MountRole::Workspace, abs("/home/op/proj"))],
            harness_image: None,
        };
        let resolved = resolve_launch(&vm_recipe(), &params, |role| match role {
            MountRole::Harness => MountRealization::GuestTmpfs,
            _ => MountRealization::HostBind,
        })
        .unwrap();

        assert!(
            resolved.spec.mounts.contains(&Mount::Bind {
                host: abs("/home/op/proj"),
                guest: PathBuf::from("/workspace"),
                readonly: false,
            }),
            "the workspace role must bind its supplied host path; mounts={:?}",
            resolved.spec.mounts
        );
        assert!(
            resolved.spec.mounts.contains(&Mount::Tmpfs {
                guest: PathBuf::from("/harness"),
                size_bytes: VM_ROLE_TMPFS_SIZE_BYTES,
            }),
            "the harness role must stay guest scratch; mounts={:?}",
            resolved.spec.mounts
        );
    }

    /// A host path for a role the caller realizes as scratch is refused even
    /// when a SIBLING role binds — this is how `--harness <dir>` is turned
    /// away on the Firecracker tier, rather than being silently dropped on
    /// the floor (the operator's directory would otherwise just not appear).
    #[test]
    fn mixed_realization_refuses_a_path_for_the_scratch_role() {
        let params = LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, abs("/home/op/proj")),
                (MountRole::Harness, abs("/home/op/harness")),
            ],
            harness_image: None,
        };
        let err = resolve_launch(&vm_recipe(), &params, |role| match role {
            MountRole::Harness => MountRealization::GuestTmpfs,
            _ => MountRealization::HostBind,
        })
        .unwrap_err();
        let RecipeError::InvalidLaunchParams(msg) = err else {
            panic!("expected InvalidLaunchParams, got {err:?}");
        };
        assert!(
            msg.contains("guest tmpfs scratch"),
            "the refusal names the realization that rejected it (got: {msg})"
        );
    }

    // ---- GuestImage realization (release-readiness harness image) --------

    fn image_realization(role: MountRole) -> MountRealization {
        match role {
            MountRole::Harness => MountRealization::GuestImage,
            _ => MountRealization::GuestTmpfs,
        }
    }

    /// The image arm produces `Mount::HarnessImage` at the role's guest path
    /// with the kernel-derived image, beside a scratch workspace — and no
    /// Bind, so nothing claims `allow_writable_binds` for it.
    #[test]
    fn guest_image_realizes_the_harness_role_as_the_recipes_image() {
        let params = LaunchParams {
            host_paths: vec![],
            harness_image: Some(abs("/c/rid/harness_image")),
        };
        let resolved = resolve_launch(&vm_recipe(), &params, image_realization).unwrap();
        assert!(
            resolved.spec.mounts.contains(&Mount::HarnessImage {
                image: abs("/c/rid/harness_image"),
                guest: PathBuf::from("/harness"),
            }),
            "mounts={:?}",
            resolved.spec.mounts
        );
        assert!(
            !resolved
                .spec
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::Bind { .. })),
            "the image is no host Bind; mounts={:?}",
            resolved.spec.mounts
        );
    }

    /// One form per tier: a supplied harness path is refused under the image
    /// arm, never dropped and never preferred over the image.
    #[test]
    fn guest_image_refuses_a_supplied_harness_path() {
        let params = LaunchParams {
            host_paths: vec![(MountRole::Harness, abs("/home/op/harness"))],
            harness_image: Some(abs("/c/rid/harness_image")),
        };
        let err = resolve_launch(&vm_recipe(), &params, image_realization).unwrap_err();
        assert!(
            matches!(&err, RecipeError::InvalidLaunchParams(m) if m.contains("harness image")),
            "got {err:?}"
        );
    }

    /// No image location (a caller bug, or the collection unavailable) is a
    /// refusal, never a silent fall back to scratch.
    #[test]
    fn guest_image_without_a_location_refuses() {
        let err =
            resolve_launch(&vm_recipe(), &LaunchParams::default(), image_realization).unwrap_err();
        assert!(
            matches!(&err, RecipeError::InvalidLaunchParams(m) if m.contains("no image location")),
            "got {err:?}"
        );
    }

    /// A read-only harness role and a non-harness role under the image arm
    /// are both refused (neither is a shape any seed declares).
    #[test]
    fn guest_image_refuses_a_read_only_or_non_harness_role() {
        let params = LaunchParams {
            host_paths: vec![],
            harness_image: Some(abs("/c/rid/harness_image")),
        };
        let mut ro = vm_recipe();
        for m in &mut ro.mount_spec {
            m.read_write = false;
        }
        let err = resolve_launch(&ro, &params, image_realization).unwrap_err();
        assert!(
            matches!(&err, RecipeError::InvalidLaunchParams(m) if m.contains("read-only")),
            "got {err:?}"
        );
        let err =
            resolve_launch(&vm_recipe(), &params, |_| MountRealization::GuestImage).unwrap_err();
        assert!(
            matches!(&err, RecipeError::InvalidLaunchParams(m) if m.contains("only the harness role")),
            "got {err:?}"
        );
    }

    #[test]
    fn host_bind_still_requires_host_paths() {
        // The HostBind contract is untouched by the realization split.
        let err = resolve_launch(&recipe(), &LaunchParams::default(), |_| {
            MountRealization::HostBind
        })
        .unwrap_err();
        assert!(matches!(err, RecipeError::InvalidLaunchParams(_)));
    }

    /// byzantion/9.5 (+ the Windows arm, byzantion/9.10; the harness image,
    /// release-readiness): the per-role realization matrix, one row per tier
    /// × kind × role × path supplied × lifecycle axis. Table-driven over the
    /// `linux`/`windows` parameters rather than `cfg!`, so every platform's
    /// rows are covered on every lane — the point of taking the platform as
    /// arguments.
    #[test]
    fn launch_realization_is_per_role() {
        use MountRealization::{GuestImage, GuestTmpfs, HostBind};
        use MountRole::{Harness, Workspace};
        use SandboxKindRequest::{NativeVm, Unknown, Wasm};

        // (linux, windows, kind, role, path_supplied, writable_axis) → realization
        let cases = [
            // --- Firecracker: the harness is the recipe's image ----------
            // With the axis the harness is the image whatever the caller
            // passes (a supplied path is then refused by the pure layer)...
            (true, false, NativeVm, Harness, false, true, GuestImage),
            (true, false, NativeVm, Harness, true, true, GuestImage),
            // ...and without it guest tmpfs: the image is per recipe, not per
            // session, so an attenuated launch never mounts it (Q6).
            (true, false, NativeVm, Harness, false, false, GuestTmpfs),
            (true, false, NativeVm, Harness, true, false, GuestTmpfs),
            // Workspace shares when asked to (a 9p share, byzantion/9.3) and
            // is the preserved 8.3 scratch launch when not; the axis does
            // not touch it (a writable Bind claims the axis at create).
            (true, false, NativeVm, Workspace, true, true, HostBind),
            (true, false, NativeVm, Workspace, false, true, GuestTmpfs),
            (true, false, NativeVm, Workspace, false, false, GuestTmpfs),
            // --- Windows HCS: the image too -------------------------------
            (false, true, NativeVm, Harness, false, true, GuestImage),
            (false, true, NativeVm, Harness, true, true, GuestImage),
            (false, true, NativeVm, Harness, false, false, GuestTmpfs),
            // Its workspace splits as on Firecracker.
            (false, true, NativeVm, Workspace, true, true, HostBind),
            (false, true, NativeVm, Workspace, false, true, GuestTmpfs),
            // --- a kind that no launch gets this far with -----------------
            (true, false, Unknown(1), Harness, false, true, HostBind),
            (false, true, Unknown(1), Workspace, false, true, HostBind),
            (true, false, Wasm, Workspace, false, true, HostBind),
            (false, true, Wasm, Harness, false, true, HostBind),
            // --- macOS AVF keeps its virtio-fs folder until its own build -
            (false, false, NativeVm, Workspace, true, true, HostBind),
            (false, false, NativeVm, Harness, true, true, HostBind),
            (false, false, NativeVm, Harness, false, true, HostBind),
            (false, false, NativeVm, Harness, false, false, HostBind),
        ];

        for (linux, windows, kind, role, supplied, axis, want) in cases {
            assert_eq!(
                launch_realization(linux, windows, kind, role, supplied, axis),
                want,
                "linux={linux} windows={windows} kind={kind:?} role={role:?} \
                 path_supplied={supplied} writable_axis={axis}"
            );
        }
    }

    /// The macOS AVF image row (release-readiness harness image, the AVF
    /// build): built, and OFF while the operator's D3 ruling holds (the
    /// table above pins the shipped switch's rows: AVF binds). With the
    /// switch on, AVF's harness is the image — guest tmpfs
    /// without the axis, as on Firecracker and HCS — its workspace still
    /// binds, and no other platform's cell moves.
    #[test]
    fn the_avf_image_row_is_built_and_off() {
        use MountRealization::{GuestImage, GuestTmpfs, HostBind};
        use MountRole::{Harness, Workspace};
        use SandboxKindRequest::{NativeVm, Unknown, Wasm};

        const {
            assert!(
                !proxenos_sandbox::AVF_HARNESS_IMAGE,
                "the AVF harness image stays off until its security review (D3)"
            )
        };
        // (kind, role, path_supplied, writable_axis) → with the switch ON
        let on = [
            (NativeVm, Harness, false, true, GuestImage),
            (NativeVm, Harness, true, true, GuestImage),
            (NativeVm, Harness, false, false, GuestTmpfs),
            (NativeVm, Harness, true, false, GuestTmpfs),
            (NativeVm, Workspace, true, true, HostBind),
            (NativeVm, Workspace, false, true, HostBind),
            (NativeVm, Workspace, false, false, HostBind),
            (Unknown(1), Harness, false, true, HostBind),
            (Wasm, Harness, false, true, HostBind),
        ];
        for (kind, role, supplied, axis, want) in on {
            assert_eq!(
                realization_with_avf_image(true, false, false, kind, role, supplied, axis),
                want,
                "on: kind={kind:?} role={role:?} supplied={supplied} axis={axis}"
            );
            assert_eq!(
                realization_with_avf_image(false, false, false, kind, role, supplied, axis),
                HostBind,
                "off: kind={kind:?} role={role:?} supplied={supplied} axis={axis}"
            );
        }
        // The switch is macOS's alone.
        for (linux, windows) in [(true, false), (false, true)] {
            for kind in [Unknown(1), NativeVm, Wasm] {
                for role in [Harness, Workspace] {
                    for supplied in [false, true] {
                        for axis in [false, true] {
                            assert_eq!(
                                realization_with_avf_image(
                                    true, linux, windows, kind, role, supplied, axis
                                ),
                                realization_with_avf_image(
                                    false, linux, windows, kind, role, supplied, axis
                                ),
                                "linux={linux} windows={windows} {kind:?} {role:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
