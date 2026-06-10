// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! The v1.0 default recipes the daemon seeds at first start (v1.0/phase-4
//! milestone 4.6).
//!
//! v1.0 ships exactly one default — **Claude Code** (design decision 1: the
//! recipe machinery is harness-agnostic; additional harnesses are
//! operator-registered config, not code). The descriptor here is the
//! design-notes "v1.0 Claude Code default recipe" verbatim, with the
//! operator-tunable values (the npm version pin, the oMLX endpoint, the model
//! name) set to sensible documented defaults an operator overrides for their
//! environment.
//!
//! Seeding is **idempotent and operator-removable**: the daemon gates the
//! seed on a state-dir sentinel ([`SqliteRecipeRegistry::seed_default_recipes`]
//! does the silent insert), so a recipe the operator deletes does NOT come
//! back on the next restart — the sentinel persists even though the row is
//! gone.
//!
//! [`SqliteRecipeRegistry::seed_default_recipes`]: crate::SqliteRecipeRegistry::seed_default_recipes

use crate::types::{
    ApiFlavor, EndpointConfig, HarnessRecipe, Lifetime, MountRole, RecipeEnvEntry, RecipeMount,
};
use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
use proxenos_types::RecipeId;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

/// The stable id of the seeded Claude Code recipe. A fixed (rather than
/// random) id so the recipe is referenceable by docs/scripts across
/// deployments; the seed inserts it directly (bypassing the registry's
/// server-id reassignment), and operator removal of this id is permanent
/// (the sentinel does not re-seed).
const CLAUDE_CODE_RECIPE_ID: u128 = 0xC1A0_DEC0_DE00_4000_8000_0000_0000_0001;

/// The default operator-local oMLX endpoint — port 8000, oMLX's OWN serve
/// default, so the seed works against an out-of-box oMLX (Amendment 02's
/// illustrative `8080/v1` predates the oMLX port choice; live-verified at
/// v1.0/4.7). NO path suffix: the Anthropic flavor's `ANTHROPIC_BASE_URL`
/// is a host root — the SDK appends `/v1/messages` itself, and a `/v1`
/// suffix here produced a silent `/v1/v1/messages` 404 in the live
/// validation. oMLX answers that Anthropic-compatible endpoint keyless.
/// An operator pointing at a different host/port overrides
/// `endpoint_config.base_url` and the matching `network_policy`
/// destination.
const DEFAULT_OMLX_BASE_URL: &str = "http://127.0.0.1:8000";

/// The v1.0 seeded **Claude Code** default recipe (design-notes definition).
///
/// Operator-tunable values carry documented defaults:
/// - `setup_command` installs `@anthropic-ai/claude-code` UNPINNED (npm
///   `latest`) — the most-likely-to-resolve default; an operator pins a
///   version for reproducibility, and `docs/future/0015` pre-bakes the
///   harness into an image layer (removing the per-launch install entirely).
/// - `endpoint_config.base_url` points at the local oMLX default
///   (`http://127.0.0.1:8000` — a host root, the SDK appends `/v1/messages`);
///   `model_override` is `None` (Claude Code
///   uses its default model name — the documented local-model-name friction;
///   an operator sets it to a model their oMLX serves).
/// - `network_policy` permits the npm registry (setup), GitHub (harness git
///   flows), and the oMLX host (inference) — the concrete instance of a
///   recipe policy tying setup + inference + git together.
///
/// `credential_handles` is empty: v1 inference is keyless-local and the
/// launch path does not yet wire credential issuance (an operator adds git
/// credentials as a separate concern). Validated by a unit test.
pub fn claude_code_recipe() -> HarnessRecipe {
    HarnessRecipe {
        id: RecipeId(Uuid::from_u128(CLAUDE_CODE_RECIPE_ID)),
        name: "claude-code".into(),
        recipe_version: "1".into(),
        setup_command: Some(vec![
            "npm".into(),
            "install".into(),
            "-g".into(),
            "@anthropic-ai/claude-code".into(),
        ]),
        entrypoint: vec!["claude".into()],
        kind_requested: SandboxKindRequest::Native,
        limits: ResourceLimits {
            memory_bytes: 4 << 30,
            cpu_millicores: 2000,
            pids_max: Some(512),
            // Generous: an interactive Session harness lives with its session.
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
                read_write: true,
            },
        ],
        network_policy: claude_code_policy(),
        // Empty: keyless-local inference in v1; the launch path rejects a
        // non-empty credential_handles (its issuance lands with phase-5).
        credential_handles: vec![],
        endpoint_config: EndpointConfig {
            base_url: DEFAULT_OMLX_BASE_URL.into(),
            api_flavor: ApiFlavor::Anthropic,
            model_override: None,
        },
        lifetime: Lifetime::Session,
        // The sandbox rootfs is read-only on both backends, so everything
        // the harness writes must land in a writable mount — the Work
        // mount is its home: HOME=/work gives npm its cache (`/work/.npm`,
        // else `mkdir /.npm` ENOENTs the install — live-proven) and Claude
        // Code its `~/.claude*` state; npm_config_prefix points the
        // `npm install -g` into /work/.npm-global with its bin dir on
        // PATH so the `claude` entrypoint resolves. Spec env reaches
        // every exec (the agent-entrypoint's children inherit its process
        // env), so one declaration covers setup + entrypoint.
        extra_env: vec![
            RecipeEnvEntry {
                name: "HOME".into(),
                value: "/work".into(),
            },
            // The guest /tmp sits on the read-only rootfs (no tmpfs in the
            // recipe's mounts), and Claude Code dies SILENTLY at startup
            // when its embedded-ripgrep first-use test can't write the
            // temp dir (live-proven at 4.7). TMPDIR keeps node/npm/claude
            // temp files on the writable Work mount.
            RecipeEnvEntry {
                name: "TMPDIR".into(),
                value: "/work".into(),
            },
            RecipeEnvEntry {
                name: "npm_config_prefix".into(),
                value: "/work/.npm-global".into(),
            },
            RecipeEnvEntry {
                name: "PATH".into(),
                value: "/work/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
            },
        ],
        enabled: true,
    }
}

/// The seeded recipe's egress allow-list: npm (setup), GitHub apex +
/// subdomains (git flows: `api.`/`codeload.github.com`), and the local oMLX
/// host (inference). All HTTPS (v1.0 egress is CONNECT-passthrough only; the
/// loopback-`http` inference reality is the 4.7 functional question).
fn claude_code_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse("registry.npmjs.org").expect("valid host"),
                vec![443],
                vec![Protocol::Https],
            )
            .expect("valid destination"),
            AllowedDestination::new(
                DnsHostPattern::parse("github.com").expect("valid host"),
                vec![443],
                vec![Protocol::Https],
            )
            .expect("valid destination"),
            AllowedDestination::new(
                DnsHostPattern::parse("*.github.com").expect("valid host"),
                vec![443],
                vec![Protocol::Https],
            )
            .expect("valid destination"),
            AllowedDestination::new(
                DnsHostPattern::parse("127.0.0.1").expect("valid host"),
                vec![8000],
                vec![Protocol::Https],
            )
            .expect("valid destination"),
        ],
        false,
        false,
        None,
    )
    .expect("valid default policy")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{decode_recipe, encode_recipe};

    #[test]
    fn claude_code_recipe_is_valid_and_launchable() {
        let r = claude_code_recipe();
        // Validates against the domain rules...
        r.validate()
            .expect("the seeded default recipe must validate");
        // ...and is launchable: the v1 launch path rejects a non-empty
        // credential_handles, so the seed must declare none.
        assert!(
            r.credential_handles.is_empty(),
            "the seeded recipe must have no credential_handles (v1 launch rejects them)"
        );
        assert!(r.enabled, "the seeded default must be enabled");
        assert_eq!(r.name, "claude-code");
    }

    #[test]
    fn claude_code_recipe_round_trips() {
        let r = claude_code_recipe();
        let bytes = encode_recipe(&r).expect("encode");
        let back = decode_recipe(&bytes).expect("decode");
        assert_eq!(r, back);
    }
}
