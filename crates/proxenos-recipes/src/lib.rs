// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Harness-recipe domain types and their prost codec (v1.0/phase-4).
//!
//! A [`HarnessRecipe`] is the declarative spec for launching an agentic
//! harness in a sandbox — everything the foundation + phase-3 already made
//! launchable (kind, limits, mount structure, network policy, credential
//! references, lifetime) plus the harness-specific bits (setup command,
//! entrypoint, inference-endpoint config). The daemon's `recipe_launch`
//! resolves a stored recipe into the existing `SandboxCreateRequest`,
//! pre-issuing the capabilities the recipe declares; the design basis is
//! `docs/prds/v1.0/phase-4-harness-recipes.md` and its design notes.
//!
//! Milestone 4.1 shipped the types + proto + codec; milestone 4.2 adds the
//! durable [`RecipeRegistry`] (the [`SqliteRecipeRegistry`] over the `0005`
//! migration) plus its `recipe.registered` / `recipe.removed` audit kinds.
//! The `RecipeManage` capability gate, `recipe_launch`, and the IPC surface
//! arrive in 4.3 / 4.5.

#![deny(missing_docs)]

pub mod agent_instructions;
pub mod codec;
pub mod defaults;
pub mod diff;
pub mod error;
pub mod harness_folder;
pub mod launch;
pub mod registry;
pub mod registry_impl;
mod store;
pub mod types;

pub use agent_instructions::{
    AGENT_INSTRUCTIONS_ENV, AGENT_INSTRUCTIONS_PRESETS, AgentInstructionsPreset,
    DEFAULT_AGENT_INSTRUCTIONS_TEXT,
};
pub use defaults::{
    SeededRecipe, claude_code_broker_recipe, claude_code_interactive_broker_variant,
    claude_code_variant, hermes_broker_recipe, opencode_broker_recipe, pi_broker_recipe,
    seeded_recipes,
};
pub use error::RecipeError;
pub use launch::{
    KEYLESS_LOCAL_API_KEY, LaunchParams, MountRealization, ResolvedLaunch,
    VM_ROLE_TMPFS_SIZE_BYTES, launch_realization, resolve_launch,
};
pub use registry::RecipeRegistry;
pub use registry_impl::{SqliteRecipeRegistry, refuse_unknown_kind};
pub use types::{
    AGENT_INSTRUCTIONS_MAX_BYTES, AgentInstructions, ApiFlavor, BROKER_BASE_URL,
    CredentialHandleRef, EndpointConfig, HarnessRecipe, Lifetime, MountRole, RecipeEnvEntry,
    RecipeMount,
};
// Re-export the id newtypes the public API takes so downstream crates
// import them from one place.
pub use proxenos_types::{CredentialId, RecipeId};
// Part of `HarnessRecipe`'s public field surface (`kind_requested`), so
// callers that build/adjust descriptors need it without a direct
// proxenos-sandbox edge (the CLI and the app name kinds).
pub use proxenos_sandbox::SandboxKindRequest;
// Part of `HarnessRecipe`'s public `network_policy` surface, so a caller
// that appends a destination (gortyn/3.4 — the CLI's `--ssh` rows) needs
// the types without a direct proxenos-capabilities edge. `AgentApproval` is
// the `agent_approval` field's type, re-exported on the same terms
// (gortyn/phase-6 — the CLI's `--agent-approval` mapper).
pub use proxenos_capabilities::{AgentApproval, AllowedDestination, DnsHostPattern, Protocol};

/// SHA-256 of the validated, canonical stored recipe descriptor. Computing
/// this at launch records the exact recipe revision that created a sandbox.
pub fn content_hash(recipe: &HarnessRecipe) -> Result<String, RecipeError> {
    Ok(hash_of_encoded(&codec::encode_recipe(recipe)?))
}

/// [`content_hash`] over bytes already encoded — the STORED descriptor
/// blob, which the registry hashes as stored, never re-encoded.
pub(crate) fn hash_of_encoded(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    proxenos_types::hex(&Sha256::digest(bytes))
}
