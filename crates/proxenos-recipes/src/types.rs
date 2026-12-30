// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Harness-recipe domain types (v1.0/phase-4).
//!
//! A [`HarnessRecipe`] is the declarative spec for launching an agentic
//! harness in a sandbox: everything the foundation + phase-3 already made
//! launchable (kind, limits, mount structure, network policy, credential
//! references, lifetime) plus the harness-specific bits (setup command,
//! entrypoint, inference-endpoint config). `recipe_launch` resolves a
//! stored recipe + launch-time params (the host paths for the mount roles)
//! into the existing `SandboxCreateRequest` — the recipe stores structure,
//! never host paths.
//!
//! Validation philosophy (the `proxenos-pools` precedent): `validate()`
//! enforces the round-trip guards (`Some("")` sentinels) and the
//! recipe-local sanity rules. It deliberately does NOT duplicate gates
//! owned elsewhere — sandbox-create validates limits and refuses
//! `mitm_enabled` (the v1.0/3.9 guardrail); duplicating those here would
//! create a second source of truth.

use crate::error::RecipeError;
use proxenos_capabilities::{AgentApproval, CredentialOperation, NetworkPolicy};
use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
use proxenos_types::{CredentialId, RecipeId};
use std::collections::HashSet;
use std::path::PathBuf;
use uuid::Uuid;

/// Which launch-time host path a [`RecipeMount`] binds. The recipe bakes
/// the guest-side structure; `recipe_launch`'s params supply one host path
/// per role used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MountRole {
    /// The workspace the harness operates on — the project/scratch code,
    /// conventionally mounted at `/workspace`. A launch argument, never
    /// stored in the recipe.
    Workspace,
    /// The harness's own writable home — its config, caches, and installed
    /// tools, conventionally mounted at `/harness`. A host bind like every
    /// mount: contents persist on the host after the sandbox ends.
    Harness,
}

/// One mount-structure entry: target path + writability + which launch
/// param supplies the host side. Realization depends on the tier AND on
/// the launch (byzantion/9.5): a bind mount of the launch-supplied host
/// path everywhere — realized as 9p shares on the Firecracker tier, which
/// has no virtio-fs — EXCEPT on Linux × `NativeVm` when the launch
/// supplies no host paths at all, where the role becomes guest-local
/// tmpfs scratch at `guest_path` (see
/// [`MountRealization`](crate::MountRealization)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeMount {
    /// Which launch-time host path this mount binds.
    pub role: MountRole,
    /// Absolute path inside the sandbox.
    pub guest_path: PathBuf,
    /// `true` mounts read-write; `false` read-only.
    pub read_write: bool,
}

/// Which env-var vocabulary the endpoint config is injected as. The
/// design-notes env-injection table is keyed by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ApiFlavor {
    /// `ANTHROPIC_BASE_URL` / `ANTHROPIC_API_KEY` / `ANTHROPIC_MODEL`.
    Anthropic,
    /// `OPENAI_BASE_URL` / `OPENAI_API_KEY` / `OPENAI_MODEL`.
    OpenAiCompatible,
}

/// The `(base_url, api_key, model)` env-var names for a flavor (the
/// design-notes injection vocabulary). The `base_url` and `model` vars are
/// endpoint-controlled (a credential handle may not target them); the
/// `api_key` var is the **credential slot** — `endpoint_config` seeds a
/// keyless placeholder, a declared `credential_handles` entry replaces it.
/// Shared by `build_env` (launch) and `validate` (the protected-var guard).
pub(crate) fn endpoint_vars(flavor: ApiFlavor) -> (&'static str, &'static str, &'static str) {
    match flavor {
        ApiFlavor::Anthropic => ("ANTHROPIC_BASE_URL", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL"),
        ApiFlavor::OpenAiCompatible => ("OPENAI_BASE_URL", "OPENAI_API_KEY", "OPENAI_MODEL"),
    }
}

/// The recognized `base_url` sentinel naming the daemon's brokered
/// inference endpoint (v1.0/phase-7, design-notes decision 7). Validated
/// at registration; **translated at launch** to the platform's in-guest
/// loopback URL with the flavor's `/v1`-suffix convention applied
/// (`launch::build_env`). A value, not a schema field — phase-4's
/// "phase-7 flips the target with no schema change" cashing in.
pub const BROKER_BASE_URL: &str = "proxenos://broker";

/// Inference-endpoint config a recipe declares; injected into the sandbox
/// env at launch (merged with `extra_env`, endpoint vars winning).
/// `base_url` either points at a backend directly (`http`/`https`) or
/// names the daemon's brokered endpoint via [`BROKER_BASE_URL`]
/// (v1.0/phase-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointConfig {
    /// The endpoint base URL (`http`/`https`), or [`BROKER_BASE_URL`].
    pub base_url: String,
    /// Which env-var vocabulary to inject.
    pub api_flavor: ApiFlavor,
    /// Model name the harness should request, if pinned. `None` lets the
    /// harness use its default (the Claude-Code-against-local model-name
    /// friction lives here).
    pub model_override: Option<String>,
}

/// How the launched sandbox's `owning_task` is scoped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Lifetime {
    /// Session-scoped (empty `owning_task`): the sandbox lives with the
    /// launching session.
    Session,
    /// One-shot: launch mints a fresh task UUID for `owning_task`.
    OneShot,
}

/// A credential the launch issues a fresh handle for. A stored recipe
/// cannot reference a `HandleId` (handles are minted per-issuance, at
/// launch) — so the recipe names the credential + operation, and
/// `recipe_launch` issues the handle and injects an
/// `EnvValue::Credential` entry at `env_name` into the sandbox spec (the
/// backend holds it back from the command line, and it is resolved
/// post-handshake into the `CredentialEnv` frame).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialHandleRef {
    /// The credential the handle is issued for.
    pub credential_id: CredentialId,
    /// The operation the handle permits (and the spec entry names).
    pub operation: CredentialOperation,
    /// The env var the resolved secret is injected as.
    pub env_name: String,
}

/// A literal-only env entry. Deliberately not the sandbox `EnvEntry`:
/// credential-derived env comes exclusively from
/// [`HarnessRecipe::credential_handles`] (see [`CredentialHandleRef`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeEnvEntry {
    /// Variable name as it appears to the harness.
    pub name: String,
    /// Literal value.
    pub value: String,
}

/// The most bytes an install command, or the text it installs, may have. A bound on what a
/// stored recipe carries; the shipped ones are under 2 KiB.
pub const AGENT_INSTRUCTIONS_MAX_BYTES: usize = 16 * 1024;

/// The agent instructions (`future/0214`): a text, and the command that puts it
/// where this agent reads standing instructions. The launch hands the text to the
/// command; what is specific to an agent is the command alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInstructions {
    /// Run in the sandbox after the setup, as `/bin/sh -e -c <command>`.
    pub command: String,
    /// `None` = the default text of the proxd that launches, never a copy of
    /// it. `Some("")` = no text: the command still runs, so the text of an
    /// earlier launch is emptied. Anything else is the user's own text.
    pub text: Option<String>,
    /// Switched off: a launch runs no command, as without instructions. The
    /// command and the text stay here, so that switching on again brings them back.
    pub off: bool,
}

impl AgentInstructions {
    fn validate(&self) -> Result<(), RecipeError> {
        if self.command.trim().is_empty() {
            return Err(RecipeError::InvalidDescriptor(
                "agent_instructions command is blank",
            ));
        }
        let text = self.text.as_deref().unwrap_or_default();
        if self.command.len() > AGENT_INSTRUCTIONS_MAX_BYTES
            || text.len() > AGENT_INSTRUCTIONS_MAX_BYTES
        {
            return Err(RecipeError::InvalidDescriptor(
                "agent_instructions command or text is over 16 KiB",
            ));
        }
        // Neither an argument nor an environment variable can hold one.
        if self.command.contains('\0') || text.contains('\0') {
            return Err(RecipeError::InvalidDescriptor(
                "agent_instructions command or text holds a NUL byte",
            ));
        }
        Ok(())
    }
}

/// The declarative spec for launching an agentic harness in a sandbox.
/// Stored blob-authoritative in the `recipes` table (migration 0005) with
/// denormalized `name` / `enabled` columns; managed through the
/// `RecipeManage`-gated IPC surface.
#[derive(Debug, Clone, PartialEq)]
pub struct HarnessRecipe {
    /// Unique id.
    pub id: RecipeId,
    /// Human-meaningful name (e.g. `claude-code`); unique among enabled
    /// recipes.
    pub name: String,
    /// The recipe's own version, not the harness's.
    pub recipe_version: String,
    /// Run once at sandbox provision (e.g. `npm install -g
    /// @anthropic-ai/claude-code@<v>`); `None` = no setup step. The
    /// recipe's network policy must permit whatever this fetches.
    pub setup_command: Option<Vec<String>>,
    /// The harness invocation (e.g. `["claude"]`), recorded for
    /// interactive exec after provisioning.
    pub entrypoint: Vec<String>,
    /// Sandbox kind to request at create (native by default).
    pub kind_requested: SandboxKindRequest,
    /// Resource caps copied verbatim into the `SandboxSpec`; the create
    /// path validates them.
    pub limits: ResourceLimits,
    /// Mount structure; host paths are supplied at launch per role.
    pub mount_spec: Vec<RecipeMount>,
    /// The egress allow-list. The single source for both launches
    /// (`recipe_launch` issues the `NetworkPolicy` capability from it)
    /// and `get_network_policy_for_recipe` (tag 60) — they never diverge.
    pub network_policy: NetworkPolicy,
    /// Credentials to issue handles for at launch.
    pub credential_handles: Vec<CredentialHandleRef>,
    /// Attach a brokered SSH-agent socket. False preserves existing recipes.
    /// This declares presence only; factor grants control each signature.
    pub agent_brokering: bool,
    /// The key-holding seat this recipe's agent door forwards to (gortyn/4.3).
    /// `None` = the local upstream, which is what every pre-4.3 descriptor
    /// decodes to. Requires `agent_brokering`, and must be a CANONICAL
    /// lowercase hyphenated device uuid: `validate` refuses another spelling
    /// rather than rewriting it, because [`content_hash`](crate::content_hash)
    /// is taken over the encoded descriptor and a rewrite would move the hash
    /// of a recipe the operator did not change.
    pub agent_forward_target: Option<String>,
    /// The approval rung `recipe_launch` pre-issues on the sandbox's tag-28
    /// capability (gortyn/phase-6, recipe field 27): whether the sandbox may
    /// ASK the seat's human for a signature only an allowance covers.
    /// `Deny` — the default, and what every pre-phase-6 descriptor decodes
    /// to — encodes absent, so no existing recipe's content hash moves.
    /// `Prompt` requires `agent_brokering` and is refused beside
    /// `agent_forward_target`: a forwarding door never asks.
    pub agent_approval: AgentApproval,
    /// The agent instructions (`future/0214`, recipe field 28). `None` = none,
    /// which every descriptor from before the field decodes to.
    pub agent_instructions: Option<AgentInstructions>,
    /// Endpoint env-injection config.
    pub endpoint_config: EndpointConfig,
    /// How the launched sandbox's `owning_task` is scoped.
    pub lifetime: Lifetime,
    /// Additional literal env beyond the injected endpoint vars (which
    /// win on name collision).
    pub extra_env: Vec<RecipeEnvEntry>,
    /// Operator toggle (the pool-registry `enabled` precedent). A
    /// disabled recipe is not launchable and its name is reusable.
    pub enabled: bool,
}

impl HarnessRecipe {
    /// Refuse a mount `guest_path` that fails the sandbox crate's guest-path
    /// rules — the ONE rule set every sandbox create door applies
    /// ([`proxenos_sandbox::backend::check_guest_mount_path`]: absolute, in
    /// normal form, not `/`, at most 4,095 bytes, printable ASCII without
    /// `:`, `"` or whitespace, not at or under `/dev`, `/proc` or `/sys`), so a
    /// bad recipe is refused when it is registered, not when it launches.
    ///
    /// Deliberately NOT part of [`Self::validate`], which decode runs too (the
    /// gortyn/5.1 P5-1a pattern): a stored row that predates the rules must
    /// keep decoding and listing. It runs at the writer door
    /// (`insert_recipe`) and at the use door
    /// ([`crate::launch::resolve_launch`]).
    pub fn check_guest_mount_paths(&self) -> Result<(), RecipeError> {
        for m in &self.mount_spec {
            proxenos_sandbox::backend::check_guest_mount_path(&m.guest_path)
                .map_err(RecipeError::InvalidGuestPath)?;
        }
        Ok(())
    }

    /// Refuse an endpoint `base_url` that carries a user name or password:
    /// `recipe.updated` records the URL's old and new text in the audit
    /// chain, which cannot be edited, and a pasted URL's userinfo can be a
    /// token. A credential rides `credential_handles` instead.
    ///
    /// Not part of [`Self::validate`], by the same reasoning as
    /// [`Self::check_guest_mount_paths`]: it runs at the two writer doors
    /// (`insert_recipe` and `update_recipe`).
    pub fn check_base_url_userinfo(&self) -> Result<(), RecipeError> {
        match url::Url::parse(self.endpoint_config.base_url.trim()) {
            Ok(u) if !u.username().is_empty() || u.password().is_some() => {
                Err(RecipeError::InvalidDescriptor(
                    "endpoint base_url carries a user name or password; send a credential \
                     through credential_handles instead",
                ))
            }
            _ => Ok(()),
        }
    }

    /// Validate the recipe-local sanity rules and proto round-trip guards.
    ///
    /// Rejects: blank `name` / `recipe_version`; a `Some` but empty (or
    /// blank-led) `setup_command`; an empty (or blank-led) `entrypoint`;
    /// a relative or duplicate mount `guest_path`; a blank or duplicate
    /// `CredentialHandleRef::env_name`; a `base_url` that is not an
    /// `http`/`https` URL; `model_override == Some("")`; a blank or
    /// duplicate `extra_env` name; an `agent_instructions` whose command is blank, or
    /// whose command or text is over [`AGENT_INSTRUCTIONS_MAX_BYTES`] or holds a NUL
    /// byte; an embedded policy violating
    /// [`NetworkPolicy::new`]'s rules (empty destinations or
    /// `bandwidth_cap_bps == Some(0)` — re-checked here because the
    /// fields are `pub`).
    pub fn validate(&self) -> Result<(), RecipeError> {
        if self.name.trim().is_empty() {
            return Err(RecipeError::InvalidDescriptor("name is empty"));
        }
        if self.recipe_version.trim().is_empty() {
            return Err(RecipeError::InvalidDescriptor("recipe_version is empty"));
        }
        if let Some(argv) = &self.setup_command {
            validate_argv(
                argv,
                "setup_command Some but empty; use None",
                "setup_command argv[0] is blank",
            )?;
        }
        validate_argv(
            &self.entrypoint,
            "entrypoint is empty",
            "entrypoint argv[0] is blank",
        )?;

        // The full guest-path rules (`:`, whitespace, normal form, …) are
        // `check_guest_mount_paths`, not here: decode runs `validate()`, and a
        // row stored before those rules existed must keep decoding and listing.
        let mut guests = HashSet::new();
        for m in &self.mount_spec {
            // `guest_path` is a POSIX path *inside the Linux guest*, so it must
            // be validated by POSIX semantics — NOT host-OS
            // `Path::is_absolute()`, which on a Windows host is false for a
            // leading-slash path like `/workspace` (no drive prefix) and true
            // for a Windows drive path. A Windows daemon would otherwise reject
            // every guest mount and fail the default-recipe seed.
            if !m.guest_path.to_str().is_some_and(|s| s.starts_with('/')) {
                return Err(RecipeError::InvalidDescriptor(
                    "mount guest_path is not absolute",
                ));
            }
            if !guests.insert(m.guest_path.as_path()) {
                return Err(RecipeError::InvalidDescriptor("duplicate mount guest_path"));
            }
        }

        if self.agent_brokering
            && (self
                .extra_env
                .iter()
                .any(|entry| entry.name == "SSH_AUTH_SOCK")
                || self
                    .credential_handles
                    .iter()
                    .any(|entry| entry.env_name == "SSH_AUTH_SOCK"))
        {
            return Err(RecipeError::InvalidDescriptor(
                "SSH_AUTH_SOCK is supplied by agent brokering",
            ));
        }
        if let Some(target) = &self.agent_forward_target {
            if !self.agent_brokering {
                return Err(RecipeError::InvalidDescriptor(
                    "agent_forward_target requires agent_brokering",
                ));
            }
            // REFUSED, not rewritten: `content_hash` is over the encoded
            // descriptor, so canonicalizing here would silently move the hash
            // of a recipe nobody edited.
            if Uuid::parse_str(target).map(|u| u.to_string()).as_deref() != Ok(target.as_str()) {
                return Err(RecipeError::InvalidDescriptor(
                    "agent_forward_target is not a canonical device uuid",
                ));
            }
        }
        // gortyn/phase-6 (P6-18): asking a human needs the local door it
        // asks through. Without brokering there is no door; with a forwarding
        // target the door's verdict is the key-holding seat's, whose tenant
        // never prompts — a `prompt` there would be a rung nothing honours.
        if self.agent_approval == AgentApproval::Prompt {
            if !self.agent_brokering {
                return Err(RecipeError::InvalidDescriptor(
                    "agent_approval prompt requires agent_brokering",
                ));
            }
            if self.agent_forward_target.is_some() {
                return Err(RecipeError::InvalidDescriptor(
                    "agent_approval prompt is refused beside agent_forward_target",
                ));
            }
        }
        if let Some(instructions) = &self.agent_instructions {
            instructions.validate()?;
        }
        let (base_var, _key_var, model_var) = endpoint_vars(self.endpoint_config.api_flavor);
        let mut env_names = HashSet::new();
        for h in &self.credential_handles {
            if h.env_name.trim().is_empty() {
                return Err(RecipeError::InvalidDescriptor(
                    "credential handle env_name is empty",
                ));
            }
            if !env_names.insert(h.env_name.as_str()) {
                return Err(RecipeError::InvalidDescriptor(
                    "duplicate credential handle env_name",
                ));
            }
            // The *_BASE_URL / *_MODEL vars are endpoint-controlled; a
            // credential handle targeting one would silently drop the secret
            // (a loud error is far better than a key that didn't land where
            // the operator thought). The api-key var is NOT protected — it is
            // the credential slot a handle is meant to fill.
            if h.env_name == base_var || h.env_name == model_var {
                return Err(RecipeError::InvalidDescriptor(
                    "credential handle targets an endpoint-controlled var (*_BASE_URL / *_MODEL)",
                ));
            }
        }

        // The broker sentinel is accepted verbatim (v1.0/phase-7); anything
        // else must be a real http(s) URL. Exact equality, not a scheme
        // check — `proxenos://anything-else` stays an error (a typo'd
        // sentinel must fail loudly at registration, not at launch).
        if self.endpoint_config.base_url.trim() != BROKER_BASE_URL {
            match url::Url::parse(self.endpoint_config.base_url.trim()) {
                Ok(u) if matches!(u.scheme(), "http" | "https") => {}
                _ => {
                    return Err(RecipeError::InvalidDescriptor(
                        "endpoint base_url is not an http(s) URL or proxenos://broker",
                    ));
                }
            }
        }
        if let Some(m) = &self.endpoint_config.model_override
            && m.trim().is_empty()
        {
            return Err(RecipeError::InvalidDescriptor(
                "model_override Some(\"\"); use None",
            ));
        }

        let mut extra_names = HashSet::new();
        for e in &self.extra_env {
            if e.name.trim().is_empty() {
                return Err(RecipeError::InvalidDescriptor("extra_env name is empty"));
            }
            if !extra_names.insert(e.name.as_str()) {
                return Err(RecipeError::InvalidDescriptor("duplicate extra_env name"));
            }
        }

        // Re-check NetworkPolicy::new's documented rules: the policy's
        // fields are `pub`, so a hand-built recipe can carry a policy
        // that never went through the constructor.
        if self.network_policy.allowed_destinations.is_empty() {
            return Err(RecipeError::InvalidDescriptor(
                "network_policy allows no destinations",
            ));
        }
        if self.network_policy.bandwidth_cap_bps == Some(0) {
            return Err(RecipeError::InvalidDescriptor(
                "network_policy bandwidth_cap_bps Some(0); use None",
            ));
        }
        Ok(())
    }
}

fn validate_argv(
    argv: &[String],
    empty_msg: &'static str,
    blank_msg: &'static str,
) -> Result<(), RecipeError> {
    if argv.is_empty() {
        return Err(RecipeError::InvalidDescriptor(empty_msg));
    }
    if argv[0].trim().is_empty() {
        return Err(RecipeError::InvalidDescriptor(blank_msg));
    }
    Ok(())
}

// =============================================================================
// Discriminant strings (append-only; CLI vocabulary + audit payloads)
// =============================================================================

/// Stable label for a [`MountRole`] at the app/CLI boundary, derived from
/// the wire enum number — never persisted or audited (recipe blobs store the
/// proto number; the `recipe.*` audit kinds carry no role string). Renamed
/// `project`/`work` → `workspace`/`harness` at v1.0/0.10.5: a purpose-naming
/// label change, wire- and audit-safe.
pub fn mount_role_str(r: MountRole) -> &'static str {
    match r {
        MountRole::Workspace => "workspace",
        MountRole::Harness => "harness",
    }
}

/// Reverse of [`mount_role_str`].
pub fn mount_role_from_str(s: &str) -> Result<MountRole, RecipeError> {
    match s {
        "workspace" => Ok(MountRole::Workspace),
        "harness" => Ok(MountRole::Harness),
        _ => Err(RecipeError::InvalidEncoding("unknown mount role")),
    }
}

/// Stable string for an [`ApiFlavor`]. **Append-only.**
pub fn api_flavor_str(f: ApiFlavor) -> &'static str {
    match f {
        ApiFlavor::Anthropic => "anthropic",
        ApiFlavor::OpenAiCompatible => "openai_compatible",
    }
}

/// Reverse of [`api_flavor_str`].
pub fn api_flavor_from_str(s: &str) -> Result<ApiFlavor, RecipeError> {
    match s {
        "anthropic" => Ok(ApiFlavor::Anthropic),
        "openai_compatible" => Ok(ApiFlavor::OpenAiCompatible),
        _ => Err(RecipeError::InvalidEncoding("unknown api flavor")),
    }
}

/// Stable string for a [`Lifetime`]. **Append-only.**
pub fn lifetime_str(l: Lifetime) -> &'static str {
    match l {
        Lifetime::Session => "session",
        Lifetime::OneShot => "one_shot",
    }
}

/// Reverse of [`lifetime_str`].
pub fn lifetime_from_str(s: &str) -> Result<Lifetime, RecipeError> {
    match s {
        "session" => Ok(Lifetime::Session),
        "one_shot" => Ok(Lifetime::OneShot),
        _ => Err(RecipeError::InvalidEncoding("unknown lifetime")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discriminant_strings_roundtrip() {
        for r in [MountRole::Workspace, MountRole::Harness] {
            assert_eq!(mount_role_from_str(mount_role_str(r)).unwrap(), r);
        }
        for f in [ApiFlavor::Anthropic, ApiFlavor::OpenAiCompatible] {
            assert_eq!(api_flavor_from_str(api_flavor_str(f)).unwrap(), f);
        }
        for l in [Lifetime::Session, Lifetime::OneShot] {
            assert_eq!(lifetime_from_str(lifetime_str(l)).unwrap(), l);
        }
        assert!(mount_role_from_str("garbage").is_err());
        assert!(api_flavor_from_str("garbage").is_err());
        assert!(lifetime_from_str("garbage").is_err());
    }

    /// (v1.0/7.4) The broker sentinel is accepted EXACTLY: any other
    /// `proxenos://` value is a registration error (a typo'd sentinel must
    /// fail loudly here, not resolve to a dead URL at launch).
    #[test]
    fn base_url_accepts_the_broker_sentinel_exactly() {
        let mut r = crate::claude_code_broker_recipe();
        r.endpoint_config.base_url = BROKER_BASE_URL.into();
        r.validate().expect("the sentinel must validate");
        // Trimmed whitespace is tolerated (the existing URL path trims too).
        r.endpoint_config.base_url = format!(" {BROKER_BASE_URL} ");
        r.validate()
            .expect("a whitespace-padded sentinel validates");
        for bad in ["proxenos://brokers", "proxenos://", "proxenos:broker"] {
            r.endpoint_config.base_url = bad.into();
            assert!(
                r.validate().is_err(),
                "{bad:?} must be rejected — only the exact sentinel is recognized"
            );
        }
    }

    /// (v1.0/phase-12) `guest_path` is a POSIX path *inside the Linux guest* and
    /// must validate by POSIX semantics on every host OS. The original
    /// `Path::is_absolute()` check was host-OS-dependent: on a Windows host it
    /// rejected a leading-slash guest path like `/workspace` (no drive prefix)
    /// and would accept a Windows drive path — breaking the default-recipe seed
    /// on Windows. These assertions pass on Unix with either check and are the
    /// regression guard on Windows (where the old check failed `/workspace` and
    /// wrongly accepted `C:\harness`).
    #[test]
    fn guest_path_validates_by_posix_semantics() {
        let mut r = crate::claude_code_broker_recipe();
        let set = |r: &mut HarnessRecipe, p: &str| {
            r.mount_spec = vec![RecipeMount {
                role: MountRole::Workspace,
                guest_path: PathBuf::from(p),
                read_write: true,
            }];
        };
        // POSIX-absolute guest paths validate on every host.
        set(&mut r, "/workspace");
        r.validate().expect("a POSIX-absolute guest_path validates");
        set(&mut r, "/harness");
        r.validate().expect("a POSIX-absolute guest_path validates");
        // A relative guest path is rejected.
        set(&mut r, "workspace");
        assert!(r.validate().is_err(), "a relative guest_path is rejected");
        // A Windows drive path is not a valid POSIX guest path (the guest is Linux).
        set(&mut r, r"C:\harness");
        assert!(
            r.validate().is_err(),
            "a Windows drive path is not a POSIX guest_path"
        );
    }
}
