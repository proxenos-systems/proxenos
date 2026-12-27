// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-4 milestone 4.5 end-to-end test: drive the harness-recipe
//! management RPCs (tags 80-84) + the tag-60 `get_network_policy_for_recipe`
//! closure through the IPC wire protocol against a real `proxd`.
//!
//! Asserts the management surface (register assigns a server-side id; get/list
//! round-trip; the enabled-name conflict; remove frees the row; list's
//! include_disabled filter), the tag-60 resolution (a recipe's stored policy is
//! returned verbatim), the `RecipeManage` gate (every recipe RPC denies a
//! wrong-grant cap), and that the `recipe.registered` / `recipe.removed` audit
//! kinds fire. The full LAUNCH path (real create) is the device-tier 4.7 e2e;
//! the launch RPC here is covered for its gate only (the create needs a real
//! sandbox backend), with the resolution + pre-issuance proven by the kernel's
//! `recipe_launch` integration tests over a fake registry.
//!
//! Reuses the live `common` harness for the daemon spawn + IPC plumbing; recipe
//! descriptors are built directly on the wire — `limits` / `network_policy`
//! reuse the sandbox / capabilities proto shapes the harness already produces.

use crate::common::*;
use anyhow::{Result, anyhow};
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;

/// A valid `HarnessRecipeProto` on the wire. `limits` / `network_policy` reuse
/// the sandbox / capabilities proto shapes (the cross-package extern_path
/// reuse), so the harness's `minimal_limits()` / `https_policy()` slot in
/// directly. The `id` is a placeholder: the handler structurally decodes it but
/// the registry reassigns a server-side id (clients never assert identity).
fn valid_recipe_proto(name: &str, enabled: bool) -> recipes_proto::HarnessRecipeProto {
    let (_policy, policy_proto) = https_policy("example.com", 443);
    recipes_proto::HarnessRecipeProto {
        id: "00000000-0000-4000-8000-0000000000ff".into(),
        name: name.into(),
        recipe_version: "1.0.0".into(),
        setup_command: None,
        entrypoint: vec!["claude".into()],
        // UNSPECIFIED (0) decodes as the platform's own sandbox, per the
        // sandbox.proto convention.
        kind_requested: 0,
        limits: Some(minimal_limits()),
        mount_spec: vec![],
        network_policy: Some(policy_proto),
        agent_brokering: false,
        agent_forward_target: String::new(),
        // AGENT_APPROVAL_DENY, the zero: a descriptor that says nothing.
        agent_approval: 0,
        credential_handles: vec![],
        endpoint_config: Some(recipes_proto::EndpointConfigProto {
            base_url: "https://example.com".into(),
            api_flavor: recipes_proto::ApiFlavorProto::ApiFlavorAnthropic as i32,
            model_override: String::new(),
        }),
        lifetime: recipes_proto::LifetimeProto::LifetimeSession as i32,
        extra_env: vec![],
        enabled,
    }
}

async fn register_recipe(
    d: &mut LiveDaemon,
    cap: &str,
    recipe: recipes_proto::HarnessRecipeProto,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RegisterRecipe(proto::RegisterRecipeRequest {
            capability_id: cap.into(),
            recipe: Some(recipe),
        }),
    )
    .await
}

async fn get_recipe(
    d: &mut LiveDaemon,
    cap: &str,
    recipe_id: &str,
) -> Result<proto::server_frame::Body> {
    let id = d.req_id();
    round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::GetRecipe(proto::GetRecipeRequest {
            capability_id: cap.into(),
            recipe_id: recipe_id.into(),
        }),
    )
    .await
}

async fn list_recipes(
    d: &mut LiveDaemon,
    cap: &str,
    include_disabled: bool,
) -> Result<proto::ListRecipesResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListRecipes(proto::ListRecipesRequest {
            capability_id: cap.into(),
            include_disabled,
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::ListRecipes(r) => Some(r),
        _ => None,
    })
}

/// All seven recipe RPC frames carrying `cap` — for the gate-denial sweep. The
/// non-capability fields are dummies: the gate runs first, before any decode.
fn all_recipe_frames(cap: &str) -> Vec<(&'static str, proto::client_frame::Body)> {
    use proto::client_frame::Body;
    let uuid = "00000000-0000-4000-8000-0000000000bb";
    vec![
        (
            "register_recipe",
            Body::RegisterRecipe(proto::RegisterRecipeRequest {
                capability_id: cap.into(),
                recipe: Some(valid_recipe_proto("gated", true)),
            }),
        ),
        (
            "remove_recipe",
            Body::RemoveRecipe(proto::RemoveRecipeRequest {
                capability_id: cap.into(),
                recipe_id: uuid.into(),
            }),
        ),
        (
            "list_recipes",
            Body::ListRecipes(proto::ListRecipesRequest {
                capability_id: cap.into(),
                include_disabled: true,
            }),
        ),
        (
            "get_recipe",
            Body::GetRecipe(proto::GetRecipeRequest {
                capability_id: cap.into(),
                recipe_id: uuid.into(),
            }),
        ),
        (
            "launch_recipe",
            Body::LaunchRecipe(proto::LaunchRecipeRequest {
                capability_id: cap.into(),
                recipe_id: uuid.into(),
                mounts: vec![],
            }),
        ),
        (
            "update_recipe",
            Body::UpdateRecipe(proto::UpdateRecipeRequest {
                capability_id: cap.into(),
                recipe: Some(valid_recipe_proto("gated", true)),
                expected_content_hash: "00".into(),
            }),
        ),
        (
            "get_network_policy_for_recipe",
            Body::GetNetworkPolicyForRecipe(proto::GetNetworkPolicyForRecipeRequest {
                recipe_id: uuid.into(),
                capability_id: cap.into(),
            }),
        ),
    ]
}

#[tokio::test]
async fn recipe_management_through_ipc() -> Result<()> {
    // Bound concurrent daemon spawns (shared `serial_guard`); the macOS
    // shared-proxd codesign is independently flock-guarded in `ensure_proxd_signed`.
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // Register a recipe; the handler ignores the placeholder id and assigns one.
    let placeholder = "00000000-0000-4000-8000-0000000000ff";
    let alpha_id = match register_recipe(&mut d, &cap, valid_recipe_proto("alpha", true)).await? {
        proto::server_frame::Body::RegisterRecipe(r) => r.recipe_id,
        other => return Err(anyhow!("register_recipe: {other:?}")),
    };
    anyhow::ensure!(
        alpha_id != placeholder && !alpha_id.is_empty(),
        "the server should assign a fresh recipe id, got `{alpha_id}`"
    );

    // get_recipe round-trips the stored descriptor under the server id.
    let got = expect_ok(get_recipe(&mut d, &cap, &alpha_id).await?, |b| match b {
        proto::server_frame::Body::GetRecipe(r) => r.recipe,
        _ => None,
    })?;
    anyhow::ensure!(
        got.name == "alpha" && got.id == alpha_id,
        "get_recipe: {got:?}"
    );

    // Tag-60: the recipe's stored policy comes back verbatim.
    let (_, expected_policy) = https_policy("example.com", 443);
    let policy = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::GetNetworkPolicyForRecipe(
                proto::GetNetworkPolicyForRecipeRequest {
                    recipe_id: alpha_id.clone(),
                    capability_id: cap.clone(),
                },
            ),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::GetNetworkPolicyForRecipe(r) => r.policy,
            _ => None,
        })?
    };
    anyhow::ensure!(
        policy == expected_policy,
        "tag-60 should return the recipe's stored policy verbatim"
    );

    // A second enabled recipe with the same name conflicts (unique among enabled).
    match register_recipe(&mut d, &cap, valid_recipe_proto("alpha", true)).await? {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "bad_request",
                "conflict: {} {}",
                e.code,
                e.message
            );
        }
        other => return Err(anyhow!("duplicate enabled name should error: {other:?}")),
    }

    // A DISABLED recipe registers (it does not participate in the unique index).
    let beta_id = match register_recipe(&mut d, &cap, valid_recipe_proto("beta", false)).await? {
        proto::server_frame::Body::RegisterRecipe(r) => r.recipe_id,
        other => return Err(anyhow!("register disabled: {other:?}")),
    };

    // list filters on enabled: alpha only without include_disabled; both with.
    let enabled_only = list_recipes(&mut d, &cap, false).await?;
    anyhow::ensure!(
        enabled_only.recipes.iter().any(|r| r.id == alpha_id)
            && !enabled_only.recipes.iter().any(|r| r.id == beta_id),
        "include_disabled=false should show alpha, hide beta"
    );
    let all = list_recipes(&mut d, &cap, true).await?;
    anyhow::ensure!(
        all.recipes.iter().any(|r| r.id == alpha_id) && all.recipes.iter().any(|r| r.id == beta_id),
        "include_disabled=true should show both"
    );

    // remove_recipe(alpha) -> ok; get_recipe(alpha) -> not_found.
    {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::RemoveRecipe(proto::RemoveRecipeRequest {
                capability_id: cap.clone(),
                recipe_id: alpha_id.clone(),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::RemoveRecipe(_) => Some(()),
            _ => None,
        })?;
    }
    match get_recipe(&mut d, &cap, &alpha_id).await? {
        proto::server_frame::Body::Error(e) => anyhow::ensure!(e.code == "not_found"),
        other => {
            return Err(anyhow!(
                "get_recipe(removed) should be not_found: {other:?}"
            ));
        }
    }

    // The recipe.registered + recipe.removed audit kinds fired (session-attributed).
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    for kind in ["recipe.registered", "recipe.removed"] {
        let events = audit
            .query(AuditQuery {
                event_kind: Some(kind.into()),
                ..Default::default()
            })
            .await?;
        anyhow::ensure!(!events.is_empty(), "{kind} should have fired");
    }
    Ok(())
}

#[tokio::test]
async fn recipe_rpcs_require_recipe_manage() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;

    // Every recipe RPC (register/remove/list/get/launch + tag-60) gates on
    // RecipeManage: a valid-but-wrong-grant capability (sandbox_lifecycle) is
    // permission_denied on each. The gate runs before any decode/registry work,
    // so the other request fields are irrelevant — this catches a future edit
    // that drops a gate from any handler.
    let wrong = find_cap(&caps, "sandbox_lifecycle")?;
    for (name, body) in all_recipe_frames(&wrong) {
        let id = d.req_id();
        match round_trip(&mut d.conn, id, body).await? {
            proto::server_frame::Body::Error(e) => anyhow::ensure!(
                e.code == "permission_denied",
                "{name}: expected permission_denied, got {} {}",
                e.code,
                e.message
            ),
            other => return Err(anyhow!("{name}: expected error, got {other:?}")),
        }
    }
    Ok(())
}

#[tokio::test]
async fn seeded_claude_code_recipe_is_present_and_removal_survives_restart() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // The daemon seeds the brokered claude-code default recipe on first boot.
    let seeded = list_recipes(&mut d, &cap, true).await?;
    let claude = seeded
        .recipes
        .iter()
        .find(|r| r.name == "claude-code")
        .ok_or_else(|| anyhow!("the daemon should seed the brokered claude-code default recipe"))?;
    anyhow::ensure!(claude.enabled, "the seeded recipe should be enabled");
    let claude_id = claude.id.clone();

    // tag-60 resolves its policy (a non-empty allow-list: npm + github — the
    // brokered seed's inference rides the per-sandbox channel, not egress).
    let policy = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::GetNetworkPolicyForRecipe(
                proto::GetNetworkPolicyForRecipeRequest {
                    recipe_id: claude_id.clone(),
                    capability_id: cap.clone(),
                },
            ),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::GetNetworkPolicyForRecipe(r) => r.policy,
            _ => None,
        })?
    };
    anyhow::ensure!(
        !policy.allowed_destinations.is_empty(),
        "the seeded recipe's policy must permit at least the npm registry"
    );

    // Remove it, then RESTART the daemon: the state-dir sentinel must keep it
    // gone — a removed default recipe is NOT re-seeded (operator-removable).
    {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::RemoveRecipe(proto::RemoveRecipeRequest {
                capability_id: cap.clone(),
                recipe_id: claude_id.clone(),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::RemoveRecipe(_) => Some(()),
            _ => None,
        })?;
    }
    d.restart().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;
    let after = list_recipes(&mut d, &cap, true).await?;
    anyhow::ensure!(
        !after.recipes.iter().any(|r| r.id == claude_id),
        "a removed default recipe must NOT be re-seeded on restart (the sentinel respects removal)"
    );
    Ok(())
}

#[tokio::test]
async fn seeded_phase11_harnesses_present_and_brokered() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // v1.0/phase-11: the daemon seeds the brokered `pi` harness as a SECOND
    // default (its own `default-recipes-pi.seeded` generation) — the
    // OpenAI-compatible brokered shape, alongside (not replacing) claude-code.
    let seeded = list_recipes(&mut d, &cap, true).await?;
    let pi = seeded
        .recipes
        .iter()
        .find(|r| r.name == "pi")
        .ok_or_else(|| anyhow!("the daemon should seed the brokered `pi` default recipe"))?;
    anyhow::ensure!(pi.enabled, "the seeded pi recipe should be enabled");
    anyhow::ensure!(
        pi.entrypoint == ["pi".to_string()],
        "pi's entrypoint is the pi binary"
    );
    let endpoint = pi
        .endpoint_config
        .as_ref()
        .ok_or_else(|| anyhow!("pi carries an endpoint config"))?;
    anyhow::ensure!(
        endpoint.base_url == "proxenos://broker",
        "pi is brokered, not direct: {}",
        endpoint.base_url
    );
    anyhow::ensure!(
        endpoint.api_flavor == recipes_proto::ApiFlavorProto::ApiFlavorOpenaiCompatible as i32,
        "pi speaks the OpenAI-compatible flavor"
    );
    anyhow::ensure!(
        endpoint.model_override == "proxenos/default",
        "pi targets the Any alias out of box: {}",
        endpoint.model_override
    );
    anyhow::ensure!(
        pi.credential_handles.is_empty(),
        "brokered pi is keyless in-guest (the endpoint strips client auth)"
    );
    // The setup writes Pi's config from the injected endpoint env, then installs
    // (the exact shell shape is pinned by the `pi_setup_command_writes_config_from_env`
    // unit test; here just confirm a setup command is present at all).
    let argv = pi
        .setup_command
        .as_ref()
        .map(|s| s.argv.as_slice())
        .unwrap_or_default();
    anyhow::ensure!(
        argv.iter().any(|a| a.contains("models.json"))
            && argv.first().map(String::as_str) == Some("sh"),
        "pi's setup is an `sh -c` that writes ~/.pi/agent/models.json"
    );
    // OpenCode is ALSO seeded at phase-11 (its own `default-recipes-opencode.seeded`
    // generation), once its tool-calling validated live — the same brokered
    // OpenAI-compatible keyless shape.
    let opencode = seeded
        .recipes
        .iter()
        .find(|r| r.name == "opencode")
        .ok_or_else(|| anyhow!("the daemon should seed the brokered `opencode` default recipe"))?;
    let oc_ep = opencode
        .endpoint_config
        .as_ref()
        .ok_or_else(|| anyhow!("opencode carries an endpoint config"))?;
    anyhow::ensure!(
        oc_ep.base_url == "proxenos://broker"
            && oc_ep.api_flavor == recipes_proto::ApiFlavorProto::ApiFlavorOpenaiCompatible as i32
            && opencode.entrypoint == ["opencode".to_string()]
            && opencode.credential_handles.is_empty(),
        "opencode is brokered, OpenAI-compatible, and keyless"
    );
    // claude-code is STILL seeded — pi + opencode are additive (three defaults now).
    anyhow::ensure!(
        seeded.recipes.iter().any(|r| r.name == "claude-code"),
        "claude-code stays seeded alongside pi + opencode (three defaults now)"
    );
    Ok(())
}

/// byzantion/8.5 arm (c), the hermetic half — recast at byzantion/9.5 for
/// the per-launch realization seam. On Linux the VM-floor seeded recipe is
/// driven three ways on a tier-less host; the firecracker binary path is
/// stubbed to a nonexistent file so the probe fails deterministically on ANY
/// Linux host (KVM or not, embedded guest or not):
///
/// (i) a `--harness` path is REFUSED `bad_request` naming the image
/// realization: on this tier the harness role is always the recipe's harness
/// image (release-readiness; before it, guest tmpfs since byzantion/9.5 — npm
/// and bun both symlink `node_modules/.bin` and the 9p plane refuses
/// symlinks), so a supplied path is turned away rather than silently
/// dropped.
///
/// (ii) the bare no-mounts launch is unchanged — the preserved byzantion/8.3
/// scratch arm, `unavailable` here because the tier itself is absent; never a
/// silent container downgrade (ADR 0008/0023).
///
/// (iii) a WORKSPACE-ONLY launch — the shape the tier actually supports — gets
/// past resolution (workspace binds as a 9p share, harness is the image) and
/// reaches the tier check, so it surfaces `unavailable` rather than any
/// `bad_request`. That is the hermetic proof the per-role decision fired, on
/// every Linux lane, with no VM in sight: before byzantion/9.5 this same
/// request was the all-or-nothing "no host path supplied" refusal.
///
/// The tier's absence is a first-class tested state, not a skip; this runs
/// green on the hosted no-KVM lanes and creates no sandbox.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn fc_vm_floor_launch_refusals_bad_request_and_unavailable() -> Result<()> {
    let _serial = serial_guard().await;
    let test_name = "fc_vm_floor_launch_refusals_bad_request_and_unavailable";
    // Leg (iii) reaches the launch's harness-image directory step before the
    // tier refusal, under the rig's own temp HOME; the host paths are temp
    // dirs of their own, since `/tmp` (or `/var/tmp`, wherever TMPDIR is)
    // would contain that collection and be refused first.
    let workspace = tempfile::TempDir::new()?;
    let workspace_path = workspace.path().to_str().expect("a UTF-8 temp path");
    let harness = tempfile::TempDir::new()?;
    let harness_path = harness.path().to_str().expect("a UTF-8 temp path");
    let mut d = LiveDaemon::spawn_with_env(&[(
        "PROXENOS_FIRECRACKER_BINARY",
        "/nonexistent/proxenos-stubbed-firecracker",
    )])
    .await?;
    let _open = open_session(&mut d).await?;
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    let listed = list_recipes(&mut d, &cap, false).await?;
    let seed = listed
        .recipes
        .iter()
        .find(|r| r.name == "claude-code")
        .ok_or_else(|| anyhow!("the seeded claude-code recipe is missing"))?;
    anyhow::ensure!(
        seed.kind_requested
            == proxenos_proto::sandbox::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
        "the seeded claude-code requests the VM floor (byzantion/8.3)"
    );

    // (i) a supplied harness path is refused: that role is the recipe's
    // harness image on this tier whatever the caller passes (byzantion/9.5;
    // release-readiness harness image).
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.clone(),
            recipe_id: seed.id.clone(),
            mounts: vec![
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                    host_path: workspace_path.into(),
                },
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleHarness as i32,
                    host_path: harness_path.into(),
                },
            ],
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "bad_request",
                "a supplied harness path must refuse bad_request on this tier; got {} {}",
                e.code,
                e.message
            );
            anyhow::ensure!(
                e.message.contains("the recipe's harness image"),
                "the refusal names the realization that rejected it: {}",
                e.message
            );
            eprintln!(
                "{test_name}: harness path refused: {} {}",
                e.code, e.message
            );
        }
        other => anyhow::bail!("expected the harness-path refusal; got {other:?}"),
    }

    // (ii) the tier-less bare launch: typed unavailable naming the probe
    // finding.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.clone(),
            recipe_id: seed.id.clone(),
            mounts: vec![],
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "unavailable",
                "the tier-less VM-floor launch should refuse unavailable; got {} {}",
                e.code,
                e.message
            );
            anyhow::ensure!(
                e.message.contains("micro-VM") && e.message.contains("not offered"),
                "the refusal names the absent tier + the probe finding: {}",
                e.message
            );
            // release-readiness T7f: with no key, the one other tier is named
            // as the opt-in it is.
            anyhow::ensure!(
                e.message
                    .contains("`allow_container = true` under `[sandbox]`")
                    && e.message.contains("--tier container"),
                "the tier-less refusal names the container opt-in: {}",
                e.message
            );
            eprintln!(
                "{test_name}: tier-less VM-floor launch refused: {} {}",
                e.code, e.message
            );
        }
        other => anyhow::bail!("expected the tier-less refusal; got {other:?}"),
    }

    // (iii) workspace-only — the shape this tier supports. It must get PAST
    // resolution (no bad_request) to the tier check, which is the hermetic
    // proof the per-role decision fired: pre-9.5 this refused as an
    // all-or-nothing missing-path error.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.clone(),
            recipe_id: seed.id.clone(),
            mounts: vec![proto::RecipeLaunchMount {
                role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                host_path: workspace_path.into(),
            }],
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            anyhow::ensure!(
                e.code == "unavailable",
                "a workspace-only launch must reach the tier check, not refuse \
                 at resolution; got {} {}",
                e.code,
                e.message
            );
            anyhow::ensure!(
                !e.message.contains("no host path supplied"),
                "the pre-9.5 all-or-nothing refusal must NOT fire when only the \
                 workspace path is supplied (the per-role seam): {}",
                e.message
            );
            eprintln!(
                "{test_name}: workspace-only launch reached the tier check: {} {}",
                e.code, e.message
            );
        }
        other => anyhow::bail!("expected the tier-less refusal past resolution; got {other:?}"),
    }
    Ok(())
}

/// Stand-in for a micro-VM of an earlier run: a process of its own group, and an
/// ACTIVE row that names it. Needs no KVM. The process and the sandbox's id.
#[cfg(target_os = "linux")]
async fn leave_a_vm_behind(d: &mut LiveDaemon) -> Result<(tokio::process::Child, String)> {
    use prost::Message as _;
    use proxenos_sandbox::backend::firecracker::{FcHandle, read_proc_starttime};
    use time::format_description::well_known::Rfc3339;

    let _open = open_session(d).await?;
    let caps = list_capabilities(d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    let vmm = tokio::process::Command::new("sleep")
        .arg("120")
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let pid = vmm.id().ok_or_else(|| anyhow!("sleep has no pid"))? as i32;
    let handle = FcHandle {
        pid,
        starttime: read_proc_starttime(pid).ok_or_else(|| anyhow!("no start time for {pid}"))?,
    };
    let sandbox_id = uuid::Uuid::new_v4().to_string();
    let pool = open_side_pool(d.state_dir.path()).await?;
    let inserted = sqlx::query(
        "INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, \
            authorizing_capability, spec_payload, limits_payload, backend_handle, \
            effective_cpu_millicores, created_at, label) \
         SELECT ?, 'native_linux_vm', 'left-behind', user_id, id, ?, ?, ?, ?, 1000, ?, \
            'left-behind' \
         FROM sessions ORDER BY opened_at DESC LIMIT 1",
    )
    .bind(&sandbox_id)
    .bind(&cap)
    .bind(Vec::<u8>::new())
    .bind(minimal_limits().encode_to_vec())
    .bind(handle.format())
    .bind(time::OffsetDateTime::now_utc().format(&Rfc3339)?)
    .execute(&pool)
    .await?;
    pool.close().await;
    anyhow::ensure!(
        inserted.rows_affected() == 1,
        "one row, for the open session"
    );
    Ok((vmm, sandbox_id))
}

/// The process of [`leave_a_vm_behind`] was killed by the start after it.
#[cfg(target_os = "linux")]
async fn killed_by_the_next_start(vmm: &mut tokio::process::Child) -> Result<()> {
    use std::os::unix::process::ExitStatusExt as _;
    let status = tokio::time::timeout(std::time::Duration::from_secs(10), vmm.wait())
        .await
        .map_err(|_| anyhow!("the process that the row names still runs"))??;
    anyhow::ensure!(status.signal() == Some(9), "killed by proxd: {status:?}");
    Ok(())
}

/// A start that does not offer the micro-VM tier still ends the micro-VMs of
/// the run before (owed/release-readiness/t11/16): the process that an ACTIVE
/// row names is killed, the row is closed and the audit log says so. The tier is
/// absent because the Firecracker program is missing.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_start_without_the_vm_tier_ends_the_vms_of_the_run_before() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn_with_env(&[(
        "PROXENOS_FIRECRACKER_BINARY",
        "/nonexistent/proxenos-stubbed-firecracker",
    )])
    .await?;
    let (mut vmm, sandbox_id) = leave_a_vm_behind(&mut d).await?;

    d.restart().await?;

    killed_by_the_next_start(&mut vmm).await?;
    open_session(&mut d).await?;
    let summary = sandbox_get(&mut d, &sandbox_id).await?;
    anyhow::ensure!(
        summary.termination_reason == "orphaned",
        "the row is closed as orphaned: {summary:?}"
    );
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let reconciled = audit
        .query(AuditQuery::default())
        .await?
        .iter()
        .filter(|e| e.event_kind == "sandbox.orphan_reconciled")
        .count();
    anyhow::ensure!(reconciled == 1, "one orphan event, got {reconciled}");
    store.close().await;
    Ok(())
}

/// A start that fails while it unpacks the micro-VMs' guest image has ended the
/// micro-VMs of the run before by then. The old image cannot be wiped: it holds a
/// folder that nobody may read.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_start_that_cannot_unpack_the_guest_ends_the_vms_of_the_run_before() -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let test_name = "a_start_that_cannot_unpack_the_guest_ends_the_vms_of_the_run_before";
    let _serial = serial_guard().await;
    if proxenos_sandbox::firecracker_guest_image::FIRECRACKER_GUEST_IMAGE_TARBALL.is_empty() {
        defer_firecracker_tier(test_name, "this build embeds no Firecracker guest");
        return Ok(());
    }
    anyhow::ensure!(
        !rustix::process::geteuid().is_root(),
        "root reads every folder"
    );
    let mut d = LiveDaemon::spawn().await?;
    let (mut vmm, _id) = leave_a_vm_behind(&mut d).await?;
    d.kill().await?;

    // Without its `.hash` the image counts as an old one. In the rig that file
    // is a link into the unpack that the test daemons share: only the link goes.
    let image = d.state_dir.path().join("firecracker-guest");
    std::fs::remove_file(image.join(".hash"))?;
    let locked = image.join("locked");
    std::fs::create_dir(&locked)?;
    let mode = |mode| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode));
    mode(0o000)?;

    let scratch = tempfile::TempDir::new()?;
    let failed = tokio::process::Command::from(crate::isolated::isolated_proxd(
        d.state_dir.path(),
        scratch.path(),
    ))
    .args(["--log-level", "info", "--backend", "memory"])
    .kill_on_drop(true)
    .output();
    let failed = tokio::time::timeout(std::time::Duration::from_secs(60), failed).await;
    mode(0o700)?;
    let failed = failed.map_err(|_| anyhow!("proxd still runs: the wipe did not fail"))??;
    let said = String::from_utf8_lossy(&failed.stderr);
    anyhow::ensure!(
        !failed.status.success() && said.contains("unpack bundled Firecracker guest image"),
        "INSTRUMENT: the start fails at the unpack: {failed:?}"
    );
    killed_by_the_next_start(&mut vmm).await
}
