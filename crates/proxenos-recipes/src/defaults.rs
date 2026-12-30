// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The v1.0 default recipes the daemon seeds at first start (v1.0/phase-4
//! milestone 4.6; the brokered seed added at v1.0/7.4).
//!
//! v1.0 seeds three brokered defaults (v1.0/phase-11 overrides v1.0/phase-4's
//! single-seeded-default *stance* — a posture, not a constraint: seeding
//! well-supported harnesses is curation, and each seed is idempotent +
//! operator-removable, so dropping one costs an operator nothing; the recipe
//! machinery stays harness-agnostic):
//!
//! - **`claude-code`** ([`claude_code_broker_recipe`], v1.0/phase-7) — the
//!   original seeded default: brokered inference via `proxenos://broker` with the
//!   `proxenos/default` (`AliasTarget::Any`) alias as the model, so it works
//!   out-of-box against whatever the operator serves — classified or not,
//!   and at any port (the broker routes; the recipe needs no endpoint).
//! - **`pi`** ([`pi_broker_recipe`], v1.0/phase-11) — the same brokered shape
//!   in the OpenAI-compatible flavor (Pi, `@earendil-works/pi-coding-agent`).
//!   The lower-risk additional harness (Pi drives provider SDKs directly, not
//!   the Vercel AI SDK).
//! - **`opencode`** ([`opencode_broker_recipe`], v1.0/phase-11) — the same
//!   OpenAI-compatible brokered shape; seeded at the v1.0/phase-11 close once its
//!   local tool-calling was operator-validated live in an AVF sandbox (2026-06-25,
//!   the Vercel-AI-SDK risk disproven — `docs/architecture/harness-recipes.md`).
//!
//! Pi and OpenCode read their endpoint from a config file, NOT `OPENAI_BASE_URL`
//! — so each recipe's `setup_command` WRITES that config at launch from the
//! injected `$OPENAI_BASE_URL` / `$OPENAI_MODEL` (the v1.0/phase-11 provisioning
//! decision; no recipe-schema change — see `config_write_then_install`).
//!
//! The shared Claude Code shape (npm-install setup, the workspace/harness
//! mounts, the HOME/TMPDIR/npm env, limits, Anthropic flavor) lives in
//! [`claude_code_broker_recipe`] itself; [`claude_code_variant`] clones it to
//! build an operator's **direct-to-backend** recipe (override the endpoint
//! base URL, derive the matching egress destination, optionally pin the model
//! and fill the API-key credential slot). There is no longer a canonical
//! `claude-code-local` recipe: a direct-to-a-host-local-plain-HTTP backend is
//! non-functional from inside a sandbox (`docs/future/0016` — loopback bypass,
//! and the CONNECT-only egress refuses plain-HTTP), so shipping it as a recipe
//! only misled operators away from the working brokered default. Direct
//! recipes are an explicit operator choice (and work for HTTPS backends — the
//! `claude-code-api` shape); the limitation is documented, not seeded.
//!
//! One mount amendment since the design notes: the Harness mount's guest
//! destination is `/harness` (renamed from `/work` at v1.0/8.6 — pre-1.0, no
//! installs to migrate; `/work` sat confusingly beside `/workspace`, and the
//! mount is the harness's own home, which the name now states).
//!
//! The operator-registered siblings (the v1.0/phase-5 recipe arc, design-notes
//! decision 3) stay documented but unseeded: `claude-code-api` (a direct
//! hosted endpoint with a brokered API key via a launch-issued credential
//! handle — its `CredentialHandleRef` names a per-deployment credential UUID
//! no seed row can carry) and the `claude-code-subscription` runbook (mount
//! pattern only; the broker never stores subscription OAuth tokens). Runbooks:
//! `docs/architecture/harness-recipes.md`.
//!
//! **`hermes`** ([`hermes_broker_recipe`], the 2026-09 Hermes demo) is the same
//! brokered OpenAI-compatible shape as Pi and OpenCode, registerable with
//! `recipe register --harness hermes` but unseeded until its live validation is
//! recorded (OpenCode's precedent).
//!
//! Seeding is **idempotent and operator-removable**: the daemon gates the seed
//! on a per-generation state-dir sentinel (the silent insert is
//! [`SqliteRecipeRegistry::seed_recipes`]), so a recipe the operator deletes
//! does NOT come back on the next restart — the sentinel persists even though
//! the row is gone. At v1.0/0.10.5 the legacy seed set narrowed to the single
//! brokered `claude-code` (the retired v1.0/phase-4 `claude-code-local` generation,
//! `...0001`, is no longer built — its sentinel + any already-seeded row are
//! left untouched on existing state dirs); v1.0/phase-11 then added the brokered
//! `pi` and `opencode` defaults, each its own generation.
//!
//! [`SqliteRecipeRegistry::seed_recipes`]: crate::SqliteRecipeRegistry::seed_recipes

use crate::agent_instructions;
use crate::error::RecipeError;
use crate::types::{
    AgentInstructions, ApiFlavor, CredentialHandleRef, EndpointConfig, HarnessRecipe, Lifetime,
    MountRole, RecipeEnvEntry, RecipeMount, endpoint_vars,
};
use proxenos_capabilities::{
    AllowedDestination, CredentialOperation, DnsHostPattern, NetworkPolicy, Protocol,
};
use proxenos_sandbox::{ResourceLimits, SandboxKindRequest};
use proxenos_types::{CredentialId, RecipeId};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

/// The stable id of the seeded **brokered** `claude-code` recipe
/// (v1.0/phase-7) — `...0002`. (`...0001` was the retired v1.0/phase-4
/// `claude-code-local` recipe, no longer built or seeded as of v1.0/0.10.5 —
/// `docs/future/0016`; existing installs keep any already-seeded `...0001`
/// row, but nothing here references it.)
const CLAUDE_CODE_BROKER_RECIPE_ID: u128 = 0xC1A0_DEC0_DE00_4000_8000_0000_0000_0002;

/// The seeded recipes' task limit (`pids.max` counts threads). Sized for
/// cores, not for safety: a tokio build + test run peaked at 64–111 tasks in
/// 2-vCPU guests, 580 at 16 vCPUs and 1,242–1,248 on a 32-core host in the former
/// container tier, which saw every host core (512 made cargo fail with EAGAIN there).
/// Keeping a small guest answerable under a runaway is the exec cgroup's
/// memory ceiling's job in the guest, not this number's (future/0195;
/// measured 2026-10-13, rr-t7b). Recipes saved before this keep their own
/// stored value.
const SEEDED_PIDS_MAX: u32 = 4096;

/// The variable that tells Claude Code how many tokens the model's window has.
const CLAUDE_CODE_WINDOW_VAR: &str = "CLAUDE_CODE_MAX_CONTEXT_TOKENS";

/// The seeded **`claude-code`** recipe — THE v1.0 default (and the only
/// seeded one; see the module doc). Brokered inference via `proxenos://broker`
/// (translated at launch to the in-guest pump address — see `endpoint.md`)
/// with `model_override: "proxenos/default"` (the `AliasTarget::Any` alias,
/// "my best available"), so it works out-of-box against whatever the operator
/// serves — any backend, any port, zero configuration; setup+git egress only
/// (brokered inference rides the per-sandbox channel, NOT egress, so no
/// inference destination exists in the policy).
///
/// This is also the shared shape [`claude_code_variant`] clones to build an
/// operator's direct-to-backend recipe (the `claude-code-api` shape).
///
/// Operator-tunable values carry documented defaults:
/// - `setup_command` installs `@anthropic-ai/claude-code` UNPINNED (npm
///   `latest`) — the most-likely-to-resolve default; an operator pins a
///   version for reproducibility, and `docs/future/0015` pre-bakes the
///   harness into an image layer (removing the per-launch install entirely).
/// - `model_override` is the `proxenos/default` routing alias; the
///   workspace/harness mounts + the HOME/TMPDIR/npm env land everything the
///   harness writes on the writable harness mount (the RO-rootfs constraint).
///
/// `credential_handles` is empty: brokered inference is keyless in-guest (the
/// endpoint strips client auth at ingress). Validated by a unit test.
pub fn claude_code_broker_recipe() -> HarnessRecipe {
    HarnessRecipe {
        id: RecipeId(Uuid::from_u128(CLAUDE_CODE_BROKER_RECIPE_ID)),
        name: "claude-code".into(),
        recipe_version: "1".into(),
        // Q9: unpinned means "the registry's latest", so the check asks the
        // registry (`registry.npmjs.org`, already in this recipe's policy)
        // rather than trusting the harness's own updater, which nothing has
        // shown works behind the sandbox's egress allow-list. An unreachable
        // registry keeps a working install instead of failing the launch.
        setup_command: Some(vec![
            "sh".into(),
            "-c".into(),
            install_unless_installed(
                CLAUDE_CODE_IS_LATEST,
                "npm install -g @anthropic-ai/claude-code",
            ),
        ]),
        entrypoint: vec!["claude".into()],
        // byzantion/8.3 (ledger 12): the seeded brokered harnesses request
        // the separate-kernel floor. Floor semantics make this a no-op on
        // macOS/Windows (the native backend IS a VM); on Linux it routes
        // to the Firecracker tier — role mounts become guest tmpfs when the
        // launch supplies no host paths and 9p shares when it does
        // (byzantion/9.5), and a KVM-less host refuses `unavailable`.
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 4 << 30,
            cpu_millicores: 2000,
            pids_max: Some(SEEDED_PIDS_MAX),
            // Generous: an interactive Session harness lives with its session.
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
                read_write: true,
            },
        ],
        network_policy: harness_egress_policy(),
        // Empty: brokered inference is keyless in-guest (the endpoint strips
        // client auth at ingress); the operator-registered claude-code-api is
        // the direct-with-key variant (module doc).
        agent_brokering: false,
        agent_forward_target: None,
        agent_approval: proxenos_capabilities::AgentApproval::Deny,
        agent_instructions: Some(AgentInstructions {
            command: agent_instructions::CLAUDE_CODE.into(),
            text: None,
            off: false,
        }),
        credential_handles: vec![],
        endpoint_config: EndpointConfig {
            base_url: crate::types::BROKER_BASE_URL.into(),
            api_flavor: ApiFlavor::Anthropic,
            model_override: Some("proxenos/default".into()),
        },
        lifetime: Lifetime::Session,
        // The sandbox rootfs is read-only on every backend, so everything
        // the harness writes must land in a writable mount — the Work
        // mount is its home: HOME=/harness gives npm its cache
        // (`/harness/.npm`, else `mkdir /.npm` ENOENTs the install —
        // live-proven) and Claude Code its `~/.claude*` state;
        // npm_config_prefix points the `npm install -g` into
        // /harness/.npm-global with its bin dir on PATH so the `claude`
        // entrypoint resolves. Spec env reaches every exec (the
        // agent-entrypoint's children inherit its process env), so one
        // declaration covers setup + entrypoint.
        extra_env: vec![
            RecipeEnvEntry {
                name: "HOME".into(),
                value: "/harness".into(),
            },
            // The AVF guest's /tmp sits on the read-only rootfs (no tmpfs in
            // the recipe's mounts; the Firecracker guest has its own /tmp
            // tmpfs since #459), and Claude Code dies SILENTLY at startup
            // when its embedded-ripgrep first-use test can't write the
            // temp dir (live-proven at 4.7). TMPDIR keeps node/npm/claude
            // temp files on the writable Work mount on every tier.
            RecipeEnvEntry {
                name: "TMPDIR".into(),
                value: "/harness".into(),
            },
            RecipeEnvEntry {
                name: "npm_config_prefix".into(),
                value: "/harness/.npm-global".into(),
            },
            RecipeEnvEntry {
                name: "PATH".into(),
                value: "/harness/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
            },
            // Claude Code does not know the name `proxenos/default` and would
            // assume a window of 1M tokens, so it would compact too late for a
            // local model. The number is a claim the recipe makes, like
            // Hermes's `context_length` (`future/0343`).
            RecipeEnvEntry {
                name: CLAUDE_CODE_WINDOW_VAR.into(),
                value: "131072".into(),
            },
        ],
        enabled: true,
    }
}

/// A default recipe that proxd seeds, and the file in its state dir that says
/// this was done.
pub struct SeededRecipe {
    /// The file's name. Once it is there, the recipe is never seeded again.
    pub sentinel: &'static str,
    /// What is seeded.
    pub recipe: HarnessRecipe,
}

/// The recipes that proxd seeds, in the order it seeds them. Each one is a seed
/// generation with its own sentinel: a recipe that the operator removed never
/// comes back, and a later addition still lands exactly once on an existing
/// state dir. A sentinel is never renamed or used for another recipe.
///
/// - `claude-code`: the recommended default (`proxenos://broker`).
/// - `pi`: v1.0/phase-11.
/// - `opencode`: v1.0/phase-11, seeded once its local tool-calling was validated
///   live in an AVF sandbox (2026-06-25).
///
/// `default-recipes.seeded` (`claude-code-local`, v1.0/phase-4) is retired; the
/// module's text says why. No direct-to-backend recipe is seeded: that is an
/// operator's explicit choice (`recipe register --base-url`).
pub fn seeded_recipes() -> [SeededRecipe; 3] {
    [
        SeededRecipe {
            sentinel: "default-recipes-v2.seeded",
            recipe: claude_code_broker_recipe(),
        },
        SeededRecipe {
            sentinel: "default-recipes-pi.seeded",
            recipe: pi_broker_recipe(),
        },
        SeededRecipe {
            sentinel: "default-recipes-opencode.seeded",
            recipe: opencode_broker_recipe(),
        },
    ]
}

/// The harness-lifecycle egress destinations every brokered base recipe
/// needs, as EXACT hosts, all HTTPS:443 (v1.0 egress is CONNECT-passthrough
/// only):
///
/// - `registry.npmjs.org`: the setup's `npm install`. Measured 2026-09-24
///   (`future/0148`): launched from empty harness folders, the `claude-code`,
///   `pi` and `opencode` installs reached this host and no other.
/// - `github.com`: in-session HTTPS git (clone, fetch and push hit the apex).
///
/// No `*.github.com`. Egress enforces host and port, never the protocol
/// inside the tunnel (ADR 0037), so that glob also admitted
/// `ssh.github.com:443`, GitHub's SSH-over-443 endpoint, which presents
/// github.com's host keys: a sandbox with `--agent-brokering` could sign in to
/// GitHub through a seat grant without declaring `github.com:22`.
///
/// This is the seeded recipes' whole policy ([`harness_egress_policy`]); a
/// direct [`claude_code_variant`] adds its backend's host on top (derived from
/// the override URL).
fn harness_egress_destinations() -> Vec<AllowedDestination> {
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
    ]
}

/// Setup + git egress only — the brokered `claude-code` seed's policy
/// (inference rides the per-sandbox channel, not egress).
fn harness_egress_policy() -> NetworkPolicy {
    NetworkPolicy::new(harness_egress_destinations(), false, false, None)
        .expect("valid default policy")
}

/// An operator variant cloned from the seeded `claude-code` recipe — the
/// documented `claude-code-api` shape (v1.0/phase-5 design-notes decision 3) and
/// the live-test oMLX probe are both this: override the endpoint base URL
/// (deriving the matching egress destination so the policy and the
/// endpoint never drift), optionally pin the model, optionally fill the
/// flavor's API-key credential slot with a launch-issued handle
/// (`EnvInject` at the flavor's key var — `recipe_launch` mints the
/// handle; the recipe row never holds key material).
///
/// The derived destination is `host:port` from `base_url` (port
/// defaulting from the scheme), `Protocol::Https` — v1.0 egress is
/// CONNECT-only, so every destination takes the HTTPS-tunnel form
/// regardless of the endpoint scheme (a plain-`http` endpoint is the
/// documented `docs/future/0016` limitation, not a policy variation).
/// The daemon assigns a server-side id at registration; the one carried
/// here is ignored.
pub fn claude_code_variant(
    name: &str,
    base_url: Option<&str>,
    model_override: Option<&str>,
    credential_id: Option<CredentialId>,
) -> Result<HarnessRecipe, RecipeError> {
    let mut r = claude_code_broker_recipe();
    r.name = name.into();
    // Every builder requests the VM.
    r.kind_requested = SandboxKindRequest::NativeVm;
    // The endpoint defaults to the broker (the cloned base); an explicit
    // base_url may redirect it at a direct backend. `None` stays brokered.
    let base = base_url.unwrap_or(crate::types::BROKER_BASE_URL);
    if base.trim() == crate::types::BROKER_BASE_URL {
        // Brokered variant: no derived egress destination (brokered inference
        // rides the per-sandbox channel, not egress) and no credential slot —
        // the daemon strips client auth at ingress, so a launch-issued key
        // would sit unused in the guest env (a pointless exposure; loud beats
        // silent). The cloned base is already brokered (broker URL, harness
        // policy, the `proxenos/default` alias).
        if credential_id.is_some() {
            return Err(RecipeError::InvalidDescriptor(
                "a brokered (proxenos://broker) recipe takes no credential: \
                 the endpoint strips client auth at ingress",
            ));
        }
    } else {
        // Direct-to-backend variant (the `claude-code-api` shape): redirect
        // the endpoint, derive the matching egress destination so the policy
        // and the endpoint never drift, and drop the broker-only routing alias
        // (`proxenos/default` is meaningless to a direct endpoint).
        let (host, port) = split_base_url(base)?;
        r.endpoint_config.base_url = base.into();
        r.endpoint_config.model_override = None;
        // The window speaks of the broker's local models, not of this
        // endpoint's.
        r.extra_env.retain(|e| e.name != CLAUDE_CODE_WINDOW_VAR);
        let mut dests = harness_egress_destinations();
        dests.push(AllowedDestination::new(
            DnsHostPattern::parse(&host)?,
            vec![port],
            vec![Protocol::Https],
        )?);
        r.network_policy = NetworkPolicy::new(dests, false, false, None)?;
    }
    if let Some(model) = model_override {
        r.endpoint_config.model_override = Some(model.into());
    }
    if let Some(credential_id) = credential_id {
        let key_var = endpoint_vars(r.endpoint_config.api_flavor).1;
        r.credential_handles.push(CredentialHandleRef {
            credential_id,
            operation: CredentialOperation::EnvInject(key_var.into()),
            env_name: key_var.into(),
        });
    }
    r.validate()?;
    Ok(r)
}

/// The **interactive-broker** Claude Code variant (v1.0/0.10.5,
/// `docs/future/0030`): a `proxenos://broker` recipe — inference still brokers
/// to a LOCAL pool via the per-sandbox channel and the `proxenos/default`
/// alias — that additionally carries an `sk-ant-api` credential and the two
/// egress hosts interactive `claude` needs at startup.
///
/// This is the ONE recipe that attaches a credential to a brokered endpoint,
/// the narrow exception [`claude_code_variant`] deliberately refuses. The
/// reason is in the harness, not the broker: interactive `claude` (the TUI run
/// from the app's terminal pane) makes a hardcoded startup connectivity/region
/// preflight to `api.anthropic.com` + `platform.claude.com` that IGNORES
/// `ANTHROPIC_BASE_URL`, and its interactive auth gate validates
/// `ANTHROPIC_API_KEY` against that same hardcoded `api.anthropic.com` (it will
/// not broker for a non-approved key; `claude -p` skips both and needs none of
/// this). Without the placeholder token (below) the TUI needs (1) egress to those two
/// hosts and (2) a real key — NOT to authenticate the inference hop (that
/// stays keyless: the daemon strips client auth at ingress and the request
/// still routes to a local pool) but to satisfy claude's OWN preflight + auth
/// gate. The "endpoint strips client auth at ingress" invariant is therefore
/// unchanged (see `docs/architecture/{endpoint,invariants}.md` and
/// `docs/future/0030`).
///
/// `credential_id` is REQUIRED: this variant exists for a real key. The
/// keyless way is the seeded recipe itself: the placeholder token that a launch
/// gives it (`ANTHROPIC_AUTH_TOKEN`) starts interactive claude without a key and
/// without the two hosts (seen with Claude Code 2.1.358).
///
/// Operator caveats (runbook in `harness-recipes.md`): the sandbox now has
/// egress to `api.anthropic.com`/`platform.claude.com` (auth + telemetry —
/// CONNECT-passthrough, the proxy never sees the key); some of claude's
/// auxiliary calls (hardcoded-haiku title generation) route "unresolved" at
/// the broker (they don't carry `model=proxenos/default`), so only the main
/// inference brokers; a one-time in-TUI key approval
/// (`customApiKeyResponses.approved`) is required; a $0-balance key still
/// authenticates the gate.
pub fn claude_code_interactive_broker_variant(
    name: &str,
    model_override: Option<&str>,
    credential_id: CredentialId,
) -> Result<HarnessRecipe, RecipeError> {
    let mut r = claude_code_broker_recipe();
    r.name = name.into();
    // The VM, like every builder.
    r.kind_requested = SandboxKindRequest::NativeVm;
    // The brokered base's npm+github policy, plus the two hosts interactive
    // claude's hardcoded startup preflight + auth gate require (HTTPS — v1.0
    // egress is CONNECT-passthrough only). Inference still rides the
    // per-sandbox channel, not egress, and still routes to a local pool.
    let mut dests = harness_egress_destinations();
    for host in ["api.anthropic.com", "platform.claude.com"] {
        dests.push(AllowedDestination::new(
            DnsHostPattern::parse(host)?,
            vec![443],
            vec![Protocol::Https],
        )?);
    }
    r.network_policy = NetworkPolicy::new(dests, false, false, None)?;
    if let Some(model) = model_override {
        r.endpoint_config.model_override = Some(model.into());
    }
    // Attach the API key at the flavor's key var. Unlike a brokered
    // `claude_code_variant` (which refuses a credential — the inference hop
    // strips client auth), this key is for claude's OWN startup gate; the
    // recipe row stores only the id, the handle is minted at launch.
    let key_var = endpoint_vars(r.endpoint_config.api_flavor).1;
    r.credential_handles.push(CredentialHandleRef {
        credential_id,
        operation: CredentialOperation::EnvInject(key_var.into()),
        env_name: key_var.into(),
    });
    r.validate()?;
    Ok(r)
}

/// `(host, port)` from an `http(s)://host[:port]` base URL, the port
/// defaulting from the scheme. No path component (the base-url suffix
/// convention: a host root, the SDK appends its own path).
fn split_base_url(base: &str) -> Result<(String, u16), RecipeError> {
    let (rest, default_port) = if let Some(rest) = base.strip_prefix("https://") {
        (rest, 443)
    } else if let Some(rest) = base.strip_prefix("http://") {
        (rest, 80)
    } else {
        return Err(RecipeError::InvalidDescriptor(
            "base_url must start with http:// or https://",
        ));
    };
    let rest = rest.trim_end_matches('/');
    match rest.rsplit_once(':') {
        Some((host, port)) => {
            let port = port
                .parse::<u16>()
                .map_err(|_| RecipeError::InvalidDescriptor("base_url port must be a u16"))?;
            Ok((host.to_string(), port))
        }
        None => Ok((rest.to_string(), default_port)),
    }
}

// =============================================================================
// Additional brokered harnesses — Pi and OpenCode (v1.0/phase-11)
// =============================================================================
//
// Two more agentic harnesses as brokered, local-model-only recipes on the
// v1.0/phase-4 machinery. Both speak the OpenAI chat-completions protocol
// (`ApiFlavor::OpenAiCompatible`) over `proxenos://broker` and have first-class
// non-interactive modes, so the standard provision/exec path covers them — no
// `future/0030` interactive carve-out (that exists only for Claude Code's
// hardcoded TUI preflight).
//
// The ONE difference from Claude Code: Claude Code takes its endpoint from
// `ANTHROPIC_BASE_URL` (env), which the recipe already injects; Pi and OpenCode
// IGNORE `OPENAI_BASE_URL` for their base URL and read it from a config file
// (Pi: `~/.pi/agent/models.json`; OpenCode: `~/.config/opencode/opencode.json`)
// — established empirically (Pi: the maintainer DECLINED an `OPENAI_BASE_URL`
// override, `earendil-works/pi#8`; OpenCode: `provider.ts` resolves the URL from
// `options.baseURL` only). So each recipe's `setup_command` WRITES that config
// at launch from the injected `$OPENAI_BASE_URL` / `$OPENAI_MODEL`, keeping the
// file and the env identical by construction. The v1.0/phase-11 provisioning
// decision is setup_command-writes-config-from-env with NO recipe-schema change
// (a `config_files` descriptor field is the generalization to reach for at the
// THIRD config-file-driven harness — see `docs/architecture/harness-recipes.md`;
// evaluated when the third, Hermes, arrived: it does not fit, see its block).

/// The stable id of the seeded **brokered** `pi` recipe (v1.0/phase-11).
const PI_BROKER_RECIPE_ID: u128 = 0x5049_C0DE_0000_4000_8000_0000_0000_0001;

/// The pinned npm package for Pi. The `@mariozechner/*` scope is DEPRECATED in
/// favor of `@earendil-works/*` (the repo moved to `github.com/earendil-works/pi`);
/// this is the version a new install gets and the oldest one a launch keeps
/// ([`install_unless_at_least`]). `docs/future/0015` pre-bakes the harness into
/// an image layer (removing the install entirely).
const PI_NPM_PACKAGE: &str = "@earendil-works/pi-coding-agent@1.10.0";

/// The day after [`PI_NPM_PACKAGE`] was published, for npm's `--before`: Pi
/// stopped fixing the versions of its own dependencies at 1.0.1, so without a
/// date the same Pi would come with other sub-packages every week. Moves with
/// the package version.
const PI_NPM_BEFORE: &str = "2026-12-12";

/// The `node -e` program Pi's `setup_command` runs to write
/// `$HOME/.pi/agent/models.json`, and `settings.json` beside it if there is none.
///
/// It **enumerates** what the broker actually routes — `GET
/// $OPENAI_BASE_URL/models`, which the endpoint answers aliases-first, then
/// local `model_variant_id`s, then (when `use_fleet_inference` is on) the
/// fleet's — and declares every id as a Pi model, so Pi's picker offers the
/// whole routable set instead of the one pinned alias. On ANY failure (the
/// endpoint unreachable, a non-JSON body, an empty list) it falls back to the
/// single `$OPENAI_MODEL` entry: the degraded config is byte-identical to the
/// pre-enumeration one, so a failed fetch never fails the launch. The failure
/// is written to stderr, which the launch's `setup_report` captures — a
/// one-entry config is otherwise indistinguishable from a fleet of one. A recipe
/// that names no model has no `$OPENAI_MODEL`: the list is then the endpoint's
/// alone, and empty after a failure. An entry without an id must not be written:
/// Pi refuses the whole file for it.
///
/// `$OPENAI_MODEL` is placed **first** and de-duplicated out of the rest, so it
/// leads Pi's picker. List order alone does NOT make it the default: a bare `pi`
/// takes a built-in provider's model first when that provider counts as signed
/// in, and the placeholder in `OPENAI_API_KEY` signs OpenAI in. So the program
/// also writes `settings.json` with `enabledModels` set to our provider's: Pi
/// then starts on the default that the user saved (Pi adds another provider's to
/// the list when it saves it), else on the first of the list, the recipe's model
/// of this launch if it names one. The file is written only where there is none:
/// Pi keeps the user's own settings in it. An empty
/// file counts as none, and the new one is moved into place whole: a sandbox
/// killed in the middle of the write must not leave a file that every later
/// launch takes for the user's. Until then it has a random name, opened with
/// `wx`: a fixed one could be a file or a link of the user's. A link stays a
/// link, one that leads nowhere too, and the file behind it keeps its mode. Only
/// a regular file is replaced: `/dev/null` reads as empty too. A settings file
/// that cannot be read or written, or is a link to nothing, does not end the
/// launch; the reason goes to stderr, without the file's text.
///
/// The fetch is bounded by a 10s `AbortSignal.timeout`. Unbounded, a broker that
/// accepts the connection but never answers would stall every launch for
/// undici's 300s header timeout before falling back — inside, but needlessly
/// close to, `SETUP_COMMAND_WALL_TIME`.
///
/// Three shape rules, each load-bearing:
/// - **No `'` anywhere.** The program is delivered as `node -e '<js>'`, so one
///   single quote would end the shell string. Pinned by
///   `pi_models_js_is_single_quote_free`.
/// - **Env is read by node at runtime** (`process.env.*`), NOT expanded by the
///   shell. That is why Pi no longer uses the unquoted-heredoc mechanism in
///   [`config_write_then_install`]: inside `'…'` nothing expands, and
///   `process.env` is the more direct read.
/// - **`fs.writeFileSync`, never `>` redirection.** A crashing node must not be
///   able to leave a truncated/empty `models.json`; with redirection the shell
///   creates the file before node ever runs.
const PI_MODELS_JS: &str = concat!(
    "const fs=require(\"fs\");",
    "const base=process.env.OPENAI_BASE_URL,key=process.env.OPENAI_API_KEY,",
    "fb=process.env.OPENAI_MODEL;",
    "const w=(ids)=>fs.writeFileSync(process.env.HOME+\"/.pi/agent/models.json\",",
    "JSON.stringify({providers:{proxenos:{baseUrl:base,api:\"openai-completions\",",
    "apiKey:key,models:ids.filter(Boolean).map(id=>({id}))}}}));",
    "const put=(f,o)=>{let m;try{f=fs.realpathSync(f);m=fs.statSync(f).mode;}",
    "catch(e){if(e.code!==\"ENOENT\")throw e;}",
    "const t=f+\".\"+require(\"crypto\").randomUUID()+\".tmp\",d=fs.openSync(t,\"wx\");",
    "try{if(m)fs.fchmodSync(d,m&4095);",
    "fs.writeFileSync(d,JSON.stringify(o));fs.fsyncSync(d);fs.closeSync(d);",
    "fs.renameSync(t,f);}catch(e){fs.rmSync(t,{force:true});throw e;}};",
    "const sf=process.env.HOME+\"/.pi/agent/settings.json\";",
    "try{const there=fs.lstatSync(sf,{throwIfNoEntry:false}),",
    "s=there&&fs.statSync(sf,{throwIfNoEntry:false});",
    "if(there&&!s)throw{code:\"a link to nothing\"};",
    "if(s&&!s.isFile())throw{code:\"not a regular file\"};",
    "if(!s||fs.readFileSync(sf,\"utf8\")===\"\")put(sf,{enabledModels:[\"proxenos/**\"]});",
    "}catch(e){console.error(\"proxenos: Pi settings left as they are: \"+(e.code||e.name));}",
    "fetch(base+\"/models\",{signal:AbortSignal.timeout(10000)})",
    ".then(r=>r.json()).then(j=>{",
    "const ids=(j.data||[]).map(m=>m.id).filter(Boolean);",
    "if(!ids.length)throw Error(\"no model listed\");",
    "w([fb].concat(ids.filter(id=>id!==fb)));",
    "}).catch((e)=>{",
    "console.error(\"proxenos: model enumeration failed, keeping \"+(fb||\"no model\")+\": \"+e);",
    "w([fb]);});",
);

/// The shared **brokered, OpenAI-compatible** recipe shape Pi and OpenCode
/// clone — the [`claude_code_broker_recipe`] analogue for the OpenAI flavor:
/// `proxenos://broker` + the `proxenos/default` (`AliasTarget::Any`) alias,
/// keyless in-guest (the endpoint strips client auth at ingress), the
/// workspace/harness mounts, [`harness_egress_policy`] (setup+git only — no
/// inference destination, brokered inference rides the per-sandbox channel), and
/// the HOME/TMPDIR/npm env that lands everything the harness writes on the
/// writable harness mount (the RO-rootfs constraint). `setup_command`,
/// `entrypoint` and `install_command` (`agent_instructions.rs`) are the per-harness bits.
fn openai_broker_recipe(
    id: u128,
    name: &str,
    setup_command: Vec<String>,
    entrypoint: Vec<String>,
    install_command: &str,
) -> HarnessRecipe {
    HarnessRecipe {
        id: RecipeId(Uuid::from_u128(id)),
        name: name.into(),
        recipe_version: "1".into(),
        setup_command: Some(setup_command),
        entrypoint,
        // byzantion/8.3 (ledger 12): the VM floor, exactly as
        // `claude_code_broker_recipe` — see the comment there.
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 4 << 30,
            cpu_millicores: 2000,
            pids_max: Some(SEEDED_PIDS_MAX),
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
                read_write: true,
            },
        ],
        network_policy: harness_egress_policy(),
        // Empty: brokered inference is keyless in-guest (the endpoint strips
        // client auth at ingress). The injected `OPENAI_API_KEY` placeholder is
        // inert — these harnesses just need the var/config slot populated.
        agent_brokering: false,
        agent_forward_target: None,
        agent_approval: proxenos_capabilities::AgentApproval::Deny,
        agent_instructions: Some(AgentInstructions {
            command: install_command.into(),
            text: None,
            off: false,
        }),
        credential_handles: vec![],
        endpoint_config: EndpointConfig {
            base_url: crate::types::BROKER_BASE_URL.into(),
            api_flavor: ApiFlavor::OpenAiCompatible,
            model_override: Some("proxenos/default".into()),
        },
        lifetime: Lifetime::Session,
        // Identical to the Claude Code shape: the RO rootfs forces everything
        // the harness writes onto the writable harness mount (HOME=/harness:
        // npm cache + global prefix, the harness's own `~/.pi`/`~/.config`
        // state), and TMPDIR keeps temp files off the RO `/tmp`. Spec env
        // reaches every exec (children inherit the entrypoint's env), so this
        // one declaration covers BOTH the setup_command (which reads
        // `$OPENAI_BASE_URL` to write the config) and the entrypoint.
        extra_env: vec![
            RecipeEnvEntry {
                name: "HOME".into(),
                value: "/harness".into(),
            },
            RecipeEnvEntry {
                name: "TMPDIR".into(),
                value: "/harness".into(),
            },
            RecipeEnvEntry {
                name: "npm_config_prefix".into(),
                value: "/harness/.npm-global".into(),
            },
            RecipeEnvEntry {
                name: "PATH".into(),
                value: "/harness/.npm-global/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
            },
        ],
        enabled: true,
    }
}

/// Claude Code is installed and is the registry's latest — or the registry
/// cannot be asked (offline), and the installed one runs. The registry ask
/// takes no retries and a short timeout, so an unreachable registry costs a
/// launch seconds, not npm's default retry backoff. Measured 2026-10-20
/// (odin, no TTY, a fresh `HOME`): `claude --version` prints
/// `2.1.305 (Claude Code)`, whose first field equals `npm view`'s `2.1.305`.
const CLAUDE_CODE_IS_LATEST: &str = "{ latest=$(npm view --fetch-retries=0 --fetch-timeout=15000 @anthropic-ai/claude-code version 2>/dev/null || true); \
     installed=$(claude --version 2>/dev/null | awk '{print $1}'); \
     [ -n \"$installed\" ] && { [ -z \"$latest\" ] || [ \"$installed\" = \"$latest\" ]; }; }";

/// Q9 (the operator's ruling of 2026-10-19, built with the harness image): the
/// seeded setups reinstall only when the harness is missing or is not a wanted
/// one, because the harness home now persists across launches on every VM tier.
/// The check RUNS the harness (`--version`), so an install torn by an unflushed
/// stop (finding F1) fails the check and is reinstalled rather than skipped.
/// The launch's `setup_report` shows which branch ran.
fn install_unless_installed(check: &str, install: &str) -> String {
    format!(
        "if {check}; then echo 'proxenos: the harness is already installed; skipping the install'; \
         else {install}; fi"
    )
}

/// npm's own version comparison, where every guest image has it (each image's
/// Containerfile copies Node's whole module tree to this place).
const NPM_SEMVER: &str = "/usr/local/lib/node_modules/npm/node_modules/semver";

/// [`install_unless_installed`] for an npm `package` (`name@version`) whose
/// version is a MINIMUM: a harness that the user updated stays, an older one is
/// replaced by exactly `version`. The installed version is what the harness's
/// `--version` prints, through `filter`, and semver's own `coerce` finds the
/// number in it: OpenCode 2 prints `opencode v2.5.1`. A `--version` that fails
/// counts as not installed, whatever it printed (`Error 137` holds a number
/// too), and so does an answer without a number. The answer and our version go
/// to the launch's `setup_report`.
fn install_unless_at_least(bin: &str, filter: &str, package: &str, install: &str) -> String {
    let minimum = package
        .rsplit_once('@')
        .map(|(_, v)| v)
        .expect("a pinned npm package is name@version");
    let check = install_unless_installed(
        &format!(
            "node -e 'const s=require(\"{NPM_SEMVER}\"),[a,m]=process.argv.slice(1),\
             v=s.coerce(a,{{includePrerelease:true}});process.exit(v&&s.gte(v,m)?0:1)' \
             \"$installed\" {minimum}"
        ),
        install,
    );
    // `answer` takes the exit status before a filter's own can hide it. The last
    // `||`: the setup runs under `set -e`, and a missing harness is the normal
    // first launch.
    format!(
        "installed=$(answer=$({bin} --version 2>/dev/null) && echo \"$answer\"{filter}) || installed=\n\
         echo \"proxenos: {bin} installed: ${{installed:-none}}, tested: {minimum}\"\n\
         {check}"
    )
}

/// Build a `setup_command` for a config-file-driven harness: create
/// `config_dir`, write `config_json` to `config_path` via a heredoc, then run
/// `npm_install`. The heredoc delimiter is **unquoted**, so the launch-injected
/// `$OPENAI_BASE_URL` / `$OPENAI_MODEL` (and, where the JSON references it,
/// `$OPENAI_API_KEY`) expand INTO the file — the config and the env can never
/// diverge. `config_json` MUST therefore contain no `$`-prefixed token other
/// than the `$OPENAI_*` vars meant to expand (`"` and `{}` are literal in a
/// heredoc; OpenCode's own `{env:VAR}` refs survive verbatim). `set -e` makes a
/// failed config write or install fail the launch loudly (the v1.0/phase-4
/// failure-semantics: a failed setup leaves the created sandbox + a returned
/// error, never a silently-misconfigured harness).
///
/// `config_dir` / `config_path` may reference `$HOME` (quoted in the script).
/// The v1.0/phase-11 provisioning mechanism — `docs/architecture/harness-recipes.md`.
fn config_write_then_install(
    config_dir: &str,
    config_path: &str,
    config_json: &str,
    npm_install: &str,
) -> Vec<String> {
    // One `sh -c` script. `cat <<EOF` (unquoted delimiter) is the expansion
    // point; `mkdir -p` makes the parent on the RO rootfs's writable mount.
    let script = format!(
        "set -e\n\
         mkdir -p \"{config_dir}\"\n\
         cat > \"{config_path}\" <<EOF\n\
         {config_json}\n\
         EOF\n\
         {npm_install}\n"
    );
    vec!["sh".into(), "-c".into(), script]
}

/// The brokered **`pi`** recipe (v1.0/phase-11) — Pi
/// (`@earendil-works/pi-coding-agent`, a minimum version: `PI_NPM_PACKAGE`) against
/// `proxenos://broker`. Pi reads its endpoint from
/// `~/.pi/agent/models.json` (there is NO `--base-url` flag and it ignores
/// `OPENAI_BASE_URL`), so the setup writes that config BEFORE installing Pi.
/// `--ignore-scripts` is safe (no npm lifecycle scripts; the one binary dep
/// ships prebuilt WASM).
///
/// The config is **enumerated, not pinned**: the setup asks the broker what it
/// routes (`GET $OPENAI_BASE_URL/models`) and declares every id, so Pi offers
/// the operator's whole routable set — local pools, route aliases, and (with
/// `use_fleet_inference` on) other seats' models — and `--model <id>` selects
/// among them. A pinned single model was the v1.0/phase-11 shape; it survives
/// as the fetch-failure fallback. The generator is `PI_MODELS_JS`.
///
/// Non-interactive operator use (the entrypoint stays the interactive `pi`):
/// `pi --provider proxenos --model proxenos/default -p '<prompt>'` — `-p`
/// suppresses the trust prompt, and the prompt itself is POSITIONAL (`-p` is a
/// boolean). Prefer `--mode json` when scripting: Pi's default text mode
/// renders nothing to a non-TTY stdout. Runbook + the live-e2e checklist are in
/// `docs/architecture/harness-recipes.md`. Seeded as a default (the validated
/// lower-risk harness — Pi drives provider SDKs directly, not the Vercel AI
/// SDK).
pub fn pi_broker_recipe() -> HarnessRecipe {
    // `api: openai-completions` is Pi's OpenAI chat-completions provider type,
    // and the provider key `proxenos` is what `--provider proxenos` selects.
    // `mkdir -p` uses the shell's `$HOME` (the recipe's `extra_env` sets it to
    // the writable harness mount); everything inside `'…'` is opaque to the
    // shell and read by node from `process.env` instead.
    let setup = format!(
        "set -e\n\
         mkdir -p \"$HOME/.pi/agent\"\n\
         node -e '{PI_MODELS_JS}'\n\
         {}\n",
        install_unless_at_least(
            "pi",
            " | tail -1",
            PI_NPM_PACKAGE,
            &format!("npm install -g --ignore-scripts --before {PI_NPM_BEFORE} {PI_NPM_PACKAGE}"),
        )
    );
    openai_broker_recipe(
        PI_BROKER_RECIPE_ID,
        "pi",
        vec!["sh".into(), "-c".into(), setup],
        vec!["pi".into()],
        agent_instructions::PI,
    )
}

/// The stable id of the **brokered** `opencode` recipe (v1.0/phase-11). NOT
/// seeded by default — OpenCode is built on the Vercel AI SDK, whose
/// self-hosted-model tool-calling is unreliable (the load-bearing risk —
/// `docs/architecture/harness-recipes.md`), so it ships **best-effort** and
/// stays operator-registered until that tool-calling is validated live. The
/// stable id is reserved so seeding is a one-line addition once it validates.
const OPENCODE_BROKER_RECIPE_ID: u128 = 0x4F43_C0DE_0000_4000_8000_0000_0000_0001;

/// The pinned npm package for OpenCode. Unlike Pi, the install is NOT pure JS —
/// it pulls a platform-native prebuilt binary via optional-dependency packages
/// and a `postinstall` that stages it into `bin/`, so it must NOT run with
/// `--ignore-scripts`. The install fetches from `registry.npmjs.org` only (no
/// GitHub release-asset download on the npm path).
///
/// OpenCode 2 is a new package beside the old `opencode-ai`; the command is
/// still `opencode`.
const OPENCODE_NPM_PACKAGE: &str = "@opencode/cli@2.5.1";

/// OpenCode 1's package. It owns the command `opencode` too, and npm refuses to
/// overwrite another package's command, so the setup removes it first.
const OPENCODE_V1_NPM_PACKAGE: &str = "opencode-ai";

/// npm's `--before` for [`OPENCODE_NPM_PACKAGE`]; see [`PI_NPM_BEFORE`].
const OPENCODE_NPM_BEFORE: &str = "2026-12-10";

/// The brokered **`opencode`** recipe (v1.0/phase-11) — OpenCode
/// (`@opencode/cli`, the SST/Anomaly harness) against `proxenos://broker`.
/// OpenCode reads its endpoint from `~/.config/opencode/opencode.json` (a
/// custom `provider` block with `options.baseURL` via `@ai-sdk/openai-compatible`)
/// and ignores `OPENAI_BASE_URL`, so the setup writes that config from the
/// injected `$OPENAI_BASE_URL` / `$OPENAI_MODEL` (OpenCode's own
/// `{env:OPENAI_API_KEY}` ref supplies the keyless slot) BEFORE installing
/// OpenCode. NOT `--ignore-scripts` (the postinstall stages the native binary).
///
/// **Seeded at the v1.0/phase-11 close.** OpenCode is built on the Vercel AI SDK,
/// whose self-hosted-model tool-calling can be unreliable (many open issues;
/// the Pi author names this layer verbatim), so its seeding was gated on
/// operator validation of multi-turn tool-calling against a real local model.
/// That gate passed — validated live in an AVF sandbox 2026-06-25 (a brokered
/// tool-call round-trip to a local model) — so OpenCode now seeds alongside Pi
/// (`docs/architecture/harness-recipes.md`).
///
/// Non-interactive operator use: `opencode run -m proxenos/proxenos/default
/// '<prompt>'` (the entrypoint stays the interactive `opencode`).
pub fn opencode_broker_recipe() -> HarnessRecipe {
    // `npm: "@ai-sdk/openai-compatible"` is OpenCode's OpenAI-compatible custom
    // provider; `options.baseURL` is the only base-URL source (env is ignored).
    // `{env:OPENAI_API_KEY}` is OpenCode's own env-ref (no `$` — survives the
    // heredoc verbatim). The provider key `proxenos` + the model map key
    // `$OPENAI_MODEL` (= `proxenos/default`) are referenced as
    // `-m proxenos/proxenos/default`. The top-level `model` is the same
    // reference: without it OpenCode picks an OpenAI model, because the
    // placeholder in `OPENAI_API_KEY` signs that provider in.
    let setup = config_write_then_install(
        "$HOME/.config/opencode",
        "$HOME/.config/opencode/opencode.json",
        "{\"model\":\"proxenos/$OPENAI_MODEL\",\"provider\":{\"proxenos\":{\"npm\":\"@ai-sdk/openai-compatible\",\
         \"options\":{\"baseURL\":\"$OPENAI_BASE_URL\",\"apiKey\":\"{env:OPENAI_API_KEY}\"},\
         \"models\":{\"$OPENAI_MODEL\":{}}}}}",
        &install_unless_at_least(
            "opencode",
            "",
            OPENCODE_NPM_PACKAGE,
            &format!(
                "npm uninstall -g {OPENCODE_V1_NPM_PACKAGE} && \
                 npm install -g --before {OPENCODE_NPM_BEFORE} {OPENCODE_NPM_PACKAGE}"
            ),
        ),
    );
    openai_broker_recipe(
        OPENCODE_BROKER_RECIPE_ID,
        "opencode",
        setup,
        vec!["opencode".into()],
        agent_instructions::OPENCODE,
    )
}

// =============================================================================
// Hermes Agent — a registerable brokered harness (the Hermes demo, 2026-09)
// =============================================================================
//
// Hermes Agent (Nous Research) is the THIRD config-file-driven harness, the
// trigger the phase-11 provisioning decision names for a `config_files`
// descriptor field. That field does not fit it: Hermes's `config.yaml` comes
// from its installer, the recipe owns a handful of keys inside it, and the rest
// is the operator's. A whole-file template would clobber the operator's
// settings on every launch, and the edit has to run AFTER the install that
// creates the file. So `setup_command` stays the mechanism
// (`docs/architecture/harness-recipes.md` §Hermes).

/// The stable id of the **brokered** `hermes` recipe. NOT seeded — it is
/// registered with `recipe register --harness hermes` (OpenCode's precedent:
/// seed only after live validation; the decision is recorded at the demo's
/// close). The stable id is reserved so seeding is a one-line addition.
const HERMES_BROKER_RECIPE_ID: u128 = 0x4845_C0DE_0000_4000_8000_0000_0000_0001;

/// The pinned Hermes Agent release: tag `v2026.9.21` is Hermes Agent v0.21.4
/// (commit `d337b736`); the tags are dated releases. The setup clones this tag
/// and runs the tag's OWN `scripts/install.sh`, so the install logic is pinned
/// with the code. The website's `install.sh` is mutable, and it already
/// differed from the tag's copy on the day this was pinned.
const HERMES_GIT_TAG: &str = "v2026.9.21";

/// The program the `hermes` setup runs, with the install's own venv Python, on
/// EVERY launch to point Hermes at the broker. It edits
/// `$HERMES_HOME/config.yaml` in place.
///
/// - **The five `model` keys are re-asserted every launch:** `provider`,
///   `default`, `base_url`, `api_key`, `context_length`. A missing key is
///   appended to its block, and a missing block to the file.
/// - **`terminal.cwd` is only a default.** The program writes `/workspace` while
///   the key is absent or still holds one of Hermes's placeholders (`.`, `auto`,
///   `cwd`, empty). Any other value is the operator's and is kept: Hermes
///   applies `terminal.cwd` to its SSH backend too, as the REMOTE directory, so
///   re-asserting `/workspace` would break an SSH setup on every relaunch.
/// - **Every other line is the operator's**, so settings made through
///   `hermes config set` or `hermes model` survive a relaunch. That is why
///   OpenCode's whole-file heredoc is the wrong tool here.
/// - **Values come from the injected env at runtime** (`os.environ`), Pi's
///   `node -e` mechanism: `$OPENAI_MODEL` / `$OPENAI_BASE_URL` stay the single
///   source of truth, and the broker sentinel's launch-time translation never
///   becomes a literal in the recipe row. Strings are quoted with `json.dumps`,
///   which yields a valid YAML double-quoted scalar for any value.
/// - `provider: custom` with `api_key: ""` is Hermes's keyless
///   OpenAI-compatible endpoint (the broker strips client auth at ingress
///   anyway).
/// - **`context_length: 131072` is explicit** because the broker's `/v1/models`
///   carries ids only (`docs/future/0115`), and Hermes's own fallback for an
///   unknown custom endpoint is 256K. 131072 is the demo model's window (odin's
///   `qwen3.8-27b-vllm`). Hermes refuses a window under 64K.
/// - **The `/workspace` default:** otherwise Hermes's local tools work in
///   `/harness`, not the project (seen in the 2026-09-24 probe).
///
/// Shape rules, each load-bearing:
/// - **No `'` anywhere.** The program is embedded as `python -c '<py>'`
///   (pinned by `hermes_config_py_is_single_quote_free`).
/// - **Write a temp file, then `os.replace` it**, so a crash never leaves a
///   truncated config.
/// - **A missing `config.yaml` is re-seeded** from the install's template, as
///   the installer's `config` stage does.
/// - **The file stays `0600`**, Hermes's own policy for it.
const HERMES_CONFIG_PY: &str = r#"import json, os, re
path = os.path.join(os.environ["HERMES_HOME"], "config.yaml")
src = path if os.path.exists(path) else "/harness/hermes-agent/cli-config.yaml.example"
text = open(src, encoding="utf-8").read() if os.path.exists(src) else ""
want = {
    "model": {
        "provider": json.dumps("custom"),
        "default": json.dumps(os.environ["OPENAI_MODEL"]),
        "base_url": json.dumps(os.environ["OPENAI_BASE_URL"]),
        "api_key": json.dumps(""),
        "context_length": "131072",
    },
    "terminal": {"cwd": json.dumps("/workspace")},
}
def owned(key, rest):
    if key != "cwd":
        return True
    value = re.match(r"\s*(\"[^\"]*\"|[^\s#]*)", rest).group(1)
    return value.strip("\"" + chr(39)) in ("", ".", "auto", "cwd")
out, block, seen, found = [], None, set(), set()
def close():
    if block:
        out.extend("  %s: %s" % (k, v) for k, v in want[block].items() if k not in seen)
for line in text.splitlines():
    top = re.match(r"([A-Za-z_][A-Za-z0-9_-]*):", line)
    if top:
        close()
        block, seen = None, set()
        if top.group(1) in want:
            block = top.group(1)
            found.add(block)
            line = block + ":"
    elif block:
        key = re.match(r"  ([A-Za-z_][A-Za-z0-9_]*):(.*)", line)
        if key and key.group(1) in want[block]:
            if key.group(1) in seen:
                continue
            seen.add(key.group(1))
            if owned(key.group(1), key.group(2)):
                line = "  %s: %s" % (key.group(1), want[block][key.group(1)])
    out.append(line)
close()
for name in want:
    if name not in found:
        out.append(name + ":")
        out.extend("  %s: %s" % kv for kv in want[name].items())
tmp = path + ".proxenos-tmp"
with open(tmp, "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
os.chmod(tmp, 0o600)
os.replace(tmp, path)
"#;

/// The brokered **`hermes`** recipe — Hermes Agent (Nous Research) against
/// `proxenos://broker`. Registerable with `recipe register --harness hermes`,
/// NOT seeded. It is the `openai_broker_recipe` shape Pi and OpenCode share
/// (brokered, keyless, OpenAI-compatible, the VM floor), with its own egress
/// allow-list and env.
///
/// The setup installs once, then configures on every launch:
///
/// 1. **Install, guarded on the launcher** `/harness/.local/bin/hermes`. The
///    pinned tag is cloned directly, into a `.partial` directory renamed on
///    success, so an interrupted clone never passes for a checkout. Then the
///    tag's own `scripts/install.sh` runs four stages of its `--stage`
///    protocol (the surface Hermes's desktop app drives): `venv`,
///    `python-deps`, `config`, `path`.
///    - `config` runs before `path`, the reverse of upstream's order, so the
///      launcher is written last and the guard means "install completed".
///    - `--dir` is load-bearing: as root the installer defaults to an FHS
///      layout under `/usr/local/lib`, on the guest's read-only rootfs.
///    - Skipped on purpose: `prerequisites` (`venv` and `python-deps` install
///      uv and Python themselves; the rest of it wants a compiler, Node, apt
///      packages and a connectivity probe the guest doesn't have or allow; its
///      compiler check is what aborts the one-command install, an upstream
///      bug), `repository` (cloned above) and `node-deps` (browser tools: it
///      needs a compiler and a Hermes-managed Node from `nodejs.org`, which
///      stays denied).
/// 2. **SSH control sockets on tmpfs:** `/harness/hermes-ssh` becomes a
///    symlink to `/run/hermes-ssh`, made fresh on the guest's `/run` tmpfs
///    each launch. Hermes's SSH backend puts its `ControlMaster` sockets in
///    `$TMPDIR/hermes-ssh` (no setting moves them), and OpenSSH creates a
///    master's socket under a temporary name, then `link()`s it into place.
///    virtio-fs refuses that `link()` (`EBADF`, measured 2026-09-24 on
///    `/harness` and `/workspace`), so every connection authenticated and then
///    died at `muxserver_listen`, and Hermes retried, each retry a fresh
///    brokered signature. `TMPDIR` itself stays on `/harness` (the install
///    needs the disk; `/tmp` is on the read-only rootfs). A per-VM `/run` also
///    keeps two sandboxes sharing one harness folder off each other's sockets.
/// 3. **Configure:** `HERMES_CONFIG_PY` rewrites the recipe-owned keys of
///    `config.yaml` from the injected env. It runs after the install because
///    the file comes from the installer's `config` stage.
///
/// A tag bump reaches an existing harness folder only through `hermes update`
/// or a fresh folder: the guard still sees the old launcher.
///
/// Non-interactive operator use: `hermes -z '<prompt>' --yolo` (one-shot;
/// `--yolo` skips the tool-approval prompts). Runbook in
/// `docs/architecture/harness-recipes.md` §Hermes.
pub fn hermes_broker_recipe() -> HarnessRecipe {
    let setup = format!(
        r#"set -e
if [ ! -x /harness/.local/bin/hermes ]; then
  if [ ! -d /harness/hermes-agent ]; then
    rm -rf /harness/hermes-agent.partial
    git clone --depth 1 --branch {HERMES_GIT_TAG} https://github.com/NousResearch/hermes-agent.git /harness/hermes-agent.partial
    mv /harness/hermes-agent.partial /harness/hermes-agent
  fi
  for stage in venv python-deps config path; do
    bash /harness/hermes-agent/scripts/install.sh --dir /harness/hermes-agent --hermes-home "$HERMES_HOME" --non-interactive --stage "$stage"
  done
fi
mkdir -p /run/hermes-ssh
[ -L /harness/hermes-ssh ] || {{ rm -rf /harness/hermes-ssh; ln -s /run/hermes-ssh /harness/hermes-ssh; }}
/harness/hermes-agent/venv/bin/python -c '{HERMES_CONFIG_PY}'
"#
    );
    let mut r = openai_broker_recipe(
        HERMES_BROKER_RECIPE_ID,
        "hermes",
        vec!["sh".into(), "-c".into(), setup],
        vec!["hermes".into()],
        agent_instructions::HERMES,
    );
    // Exactly the hosts the install used in the 2026-09-24 probe (its allowed
    // `network.*` rows), all HTTPS:443:
    // - `astral.sh` and `releases.astral.sh`: the uv installer, the uv binary,
    //   and uv's managed CPython;
    // - `github.com`: the clone; `api.github.com`: uv's GitHub API calls;
    // - `pypi.org` and `files.pythonhosted.org`: the locked Python deps.
    // Not the brokered base's `registry.npmjs.org` (no Node step), nor
    // `*.githubusercontent.com` (never used), nor the installer's website (the
    // tag's own copy runs). `nodejs.org` (the skipped node-deps stage) and
    // `duckduckgo.com` (Hermes's web search) stay denied on purpose.
    //
    // `api.github.com` is EXACT, never a `*.github.com` glob (the base carried
    // one until `future/0148`). Egress enforces
    // host and port only (ADR 0037), so `*.github.com:443` also admits
    // `ssh.github.com:443`, GitHub's SSH-over-443 endpoint, which presents
    // github.com's host keys. With `--agent-brokering` (the demo needs it for
    // its test sshd) and a seat grant for GitHub userauth, an agent that
    // accepts an unknown host key, as Hermes's SSH backend does, could
    // authenticate to GitHub with the operator's key. Measured 2026-09-24: the
    // sandbox reached `ssh.github.com:443` and saw a host key in mac-dev's
    // GitHub signing grant.
    let dests = [
        "astral.sh",
        "releases.astral.sh",
        "github.com",
        "api.github.com",
        "pypi.org",
        "files.pythonhosted.org",
    ]
    .into_iter()
    .map(|host| {
        AllowedDestination::new(
            DnsHostPattern::parse(host).expect("valid host"),
            vec![443],
            vec![Protocol::Https],
        )
        .expect("valid destination")
    })
    .collect();
    r.network_policy = NetworkPolicy::new(dests, false, false, None).expect("valid hermes policy");
    // The brokered base's env minus npm's global prefix (no Node step), plus
    // `HERMES_HOME` (Hermes's config, memory, skills and sessions, on the
    // persistent harness mount) and the installer's launcher dir on PATH.
    // Every entry rides the guest kernel's command line, so nothing else goes
    // here.
    r.extra_env = vec![
        RecipeEnvEntry {
            name: "HOME".into(),
            value: "/harness".into(),
        },
        RecipeEnvEntry {
            name: "TMPDIR".into(),
            value: "/harness".into(),
        },
        RecipeEnvEntry {
            name: "HERMES_HOME".into(),
            value: "/harness/.hermes".into(),
        },
        RecipeEnvEntry {
            name: "PATH".into(),
            value:
                "/harness/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
                    .into(),
        },
    ];
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{decode_recipe, encode_recipe};

    /// The real `node` and npm's real `semver` on this machine, for the tests
    /// that run a setup. The guest images hold both; a developer's machine may
    /// not. CI's macOS job sets `PROXENOS_REQUIRE_SCRIPT_TOOLS=1`: there a missing tool is
    /// a failure and never a silent pass.
    #[cfg(unix)]
    fn node_and_npm_semver() -> Option<(PathBuf, PathBuf)> {
        let on_path = |name: &str| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .map(|dir| dir.join(name))
                .find(|p| p.is_file())
                .and_then(|p| p.canonicalize().ok())
        };
        // npm's real path is <npm>/bin/npm-cli.js.
        let semver = on_path("npm")
            .and_then(|npm| Some(npm.parent()?.parent()?.join("node_modules/semver")))
            .filter(|dir| dir.is_dir());
        let required = std::env::var_os("PROXENOS_REQUIRE_SCRIPT_TOOLS").is_some_and(|v| v == "1");
        let tool = |name: &str, path: Option<PathBuf>| {
            assert!(
                path.is_some() || !required,
                "PROXENOS_REQUIRE_SCRIPT_TOOLS=1, but {name} is missing"
            );
            if path.is_none() {
                eprintln!("DEFERRED: {name} is missing on this machine; nothing was checked");
            }
            path
        };
        let node = tool("node", on_path("node"));
        let semver = tool("npm's semver", semver);
        node.zip(semver)
    }

    /// Run a seeded recipe's whole setup in a throwaway home, with the real
    /// `node`, a stand-in `npm` that writes down its arguments, and `harness`
    /// as the body of a stand-in `bin` (`None`: not installed). Returns npm's
    /// calls; the setup's stderr stands in `<home>/setup-stderr`. No broker
    /// answers, so Pi takes its fallback model list.
    #[cfg(unix)]
    fn run_setup(
        recipe: HarnessRecipe,
        bin: &str,
        harness: Option<&str>,
        home: &std::path::Path,
    ) -> Option<Vec<String>> {
        run_setup_at("http://127.0.0.1:1/v1", recipe, bin, harness, home)
    }

    /// The base URL of an endpoint that answers one request with `body`.
    #[cfg(unix)]
    fn endpoint_answering(body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]).unwrap();
            let len = body.len();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
        });
        base
    }

    /// [`run_setup`] with the endpoint at `base`.
    #[cfg(unix)]
    fn run_setup_at(
        base: &str,
        recipe: HarnessRecipe,
        bin: &str,
        harness: Option<&str>,
        home: &std::path::Path,
    ) -> Option<Vec<String>> {
        use std::os::unix::fs::PermissionsExt;
        let (node, semver) = node_and_npm_semver()?;
        let tmp = tempfile::TempDir::new().unwrap();
        let calls = tmp.path().join("npm-calls");
        std::fs::write(&calls, "").unwrap();
        let write = |name: &str, body: &str| {
            let path = tmp.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        std::os::unix::fs::symlink(node, tmp.path().join("node")).unwrap();
        write("npm", &format!("echo \"$*\" >> '{}'", calls.display()));
        if let Some(body) = harness {
            write(bin, body);
        }
        let setup = recipe.setup_command.unwrap();
        assert_eq!(setup[2].matches(NPM_SEMVER).count(), 1, "{}", setup[2]);
        let script = setup[2].replace(NPM_SEMVER, semver.to_str().unwrap());
        let status = std::process::Command::new(&setup[0])
            .args([&setup[1], &script])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", tmp.path().display()))
            .env("HOME", home)
            .env("OPENAI_BASE_URL", base)
            .env("OPENAI_API_KEY", "placeholder")
            // As the launch does it: no model in the recipe, no variable.
            .envs(
                recipe
                    .endpoint_config
                    .model_override
                    .map(|model| ("OPENAI_MODEL", model)),
            )
            .stderr(std::fs::File::create(home.join("setup-stderr")).unwrap())
            .status()
            .unwrap();
        let stderr = std::fs::read_to_string(home.join("setup-stderr")).unwrap();
        assert!(status.success(), "{script}\n{stderr}");
        let calls = std::fs::read_to_string(calls).unwrap();
        Some(calls.lines().map(str::to_owned).collect())
    }

    /// Q9 with the version as a minimum: the install runs iff the harness is
    /// missing, fails (a torn install), prints no version, or is older.
    /// `1.9.0` is the row that a comparison as text gets wrong.
    #[cfg(unix)]
    #[test]
    fn a_newer_harness_stays_and_an_older_one_is_replaced() {
        for (harness, installs) in [
            (Some("echo banner; echo 1.10.0"), false),
            (Some("echo 1.10.1"), false),
            (Some("echo 2.0.0"), false),
            (Some("echo 1.9.0"), true),
            (Some("echo 0.80.2"), true),
            (Some("echo 1.10.0-beta.1"), true),
            (Some("echo not a version"), true),
            (Some("exit 139"), true),
            (Some("echo Error 137; exit 1"), true),
            (None, true),
        ] {
            let home = tempfile::TempDir::new().unwrap();
            let Some(calls) = run_setup(pi_broker_recipe(), "pi", harness, home.path()) else {
                return;
            };
            let wanted: &[&str] = if installs {
                &[
                    "install -g --ignore-scripts --before 2026-12-12 @earendil-works/pi-coding-agent@1.10.0",
                ]
            } else {
                &[]
            };
            assert_eq!(calls, wanted, "{harness:?}");
        }
    }

    /// OpenCode 1 and 2 are two packages with one command: the old one goes
    /// before the new one comes, and a current one is left alone.
    #[cfg(unix)]
    #[test]
    fn opencode_1_is_removed_before_opencode_2_is_installed() {
        for (harness, wanted) in [
            (
                Some("echo 1.17.11"),
                &[
                    "uninstall -g opencode-ai",
                    "install -g --before 2026-12-10 @opencode/cli@2.5.1",
                ][..],
            ),
            // What OpenCode 2 prints (seen 2026-12-28).
            (Some("echo opencode v2.5.1"), &[]),
            (Some("echo opencode v2.6.7"), &[]),
        ] {
            let home = tempfile::TempDir::new().unwrap();
            let Some(calls) = run_setup(opencode_broker_recipe(), "opencode", harness, home.path())
            else {
                return;
            };
            assert_eq!(calls, wanted, "{harness:?}");
        }
    }

    /// A bare `pi` and a bare `opencode` start on our model. OpenCode's default is
    /// one that the same setup declares. Pi takes the first model of our provider,
    /// so a recipe whose model was changed is followed without an edit of the
    /// settings.
    #[cfg(unix)]
    #[test]
    fn the_default_model_is_one_the_setup_declares() {
        let read =
            |home: &std::path::Path, file: &str| std::fs::read_to_string(home.join(file)).unwrap();
        let home = tempfile::TempDir::new().unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert_eq!(
            read(home.path(), ".pi/agent/settings.json"),
            r#"{"enabledModels":["proxenos/**"]}"#
        );
        assert_eq!(
            read(home.path(), ".pi/agent/models.json"),
            r#"{"providers":{"proxenos":{"baseUrl":"http://127.0.0.1:1/v1","api":"openai-completions","apiKey":"placeholder","models":[{"id":"proxenos/default"}]}}}"#
        );

        let mut edited = pi_broker_recipe();
        edited.endpoint_config.model_override = Some("proxenos/large".into());
        run_setup(edited, "pi", None, home.path()).unwrap();
        assert_eq!(
            read(home.path(), ".pi/agent/settings.json"),
            r#"{"enabledModels":["proxenos/**"]}"#
        );
        assert!(
            read(home.path(), ".pi/agent/models.json")
                .contains(r#""models":[{"id":"proxenos/large"}"#)
        );

        run_setup(opencode_broker_recipe(), "opencode", None, home.path()).unwrap();
        assert_eq!(
            read(home.path(), ".config/opencode/opencode.json"),
            concat!(
                r#"{"model":"proxenos/proxenos/default","provider":{"proxenos":{"npm":"@ai-sdk/openai-compatible","#,
                r#""options":{"baseURL":"http://127.0.0.1:1/v1","apiKey":"{env:OPENAI_API_KEY}"},"#,
                r#""models":{"proxenos/default":{}}}}}"#,
                "\n"
            )
        );
    }

    /// A recipe whose model was cleared gets no entry without an id: Pi refuses
    /// the whole file for one. The list is the endpoint's, and an endpoint that
    /// lists nothing is reported like one that does not answer.
    #[cfg(unix)]
    #[test]
    fn a_pi_recipe_without_a_model_declares_no_empty_one() {
        let listed = endpoint_answering(r#"{"data":[{"id":"proxenos/default"},{"id":"a:8b"}]}"#);
        let empty = endpoint_answering(r#"{"data":[]}"#);
        for (base, models, report) in [
            (&*listed, r#"[{"id":"proxenos/default"},{"id":"a:8b"}]"#, ""),
            (&*empty, "[]", "keeping no model: Error: no model listed"),
            ("http://127.0.0.1:1/v1", "[]", "keeping no model: TypeError"),
        ] {
            let home = tempfile::TempDir::new().unwrap();
            let mut recipe = pi_broker_recipe();
            recipe.endpoint_config.model_override = None;
            if run_setup_at(base, recipe, "pi", None, home.path()).is_none() {
                return;
            }
            let read = |name: &str| std::fs::read_to_string(home.path().join(name)).unwrap();
            let written = read(".pi/agent/models.json");
            assert!(
                written.contains(&format!(r#""models":{models}}}"#)),
                "{written}"
            );
            let stderr = read("setup-stderr");
            assert!(stderr.contains(report), "{stderr}");
            assert_eq!(
                stderr.contains("enumeration failed"),
                !report.is_empty(),
                "{stderr}"
            );
        }
    }

    /// Pi keeps the user's own settings in this file, so a file that is there
    /// stays as it is, byte for byte.
    #[cfg(unix)]
    #[test]
    fn pi_settings_that_exist_are_never_edited() {
        let home = tempfile::TempDir::new().unwrap();
        let settings = home.path().join(".pi/agent/settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        let theirs = "{ \"theme\": \"light\" }\n";
        std::fs::write(&settings, theirs).unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), theirs);
    }

    /// An empty file, as a write in place leaves it when it is cut off, holds
    /// nobody's settings, so the next launch writes the default. Nothing else
    /// stays behind in the folder.
    #[cfg(unix)]
    #[test]
    fn an_empty_pi_settings_file_gets_the_default() {
        let home = tempfile::TempDir::new().unwrap();
        let agent = home.path().join(".pi/agent");
        std::fs::create_dir_all(&agent).unwrap();
        std::fs::write(agent.join("settings.json"), "").unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert_eq!(
            std::fs::read_to_string(agent.join("settings.json")).unwrap(),
            r#"{"enabledModels":["proxenos/**"]}"#
        );
        let mut names: Vec<_> = std::fs::read_dir(&agent)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["models.json", "settings.json"]);
    }

    /// A user's link named `settings.json.tmp` is not written through or moved:
    /// the setup's own temporary file must not have a name that can be taken.
    #[cfg(unix)]
    #[test]
    fn the_pi_setup_leaves_a_users_tmp_link_alone() {
        let home = tempfile::TempDir::new().unwrap();
        let agent = home.path().join(".pi/agent");
        std::fs::create_dir_all(&agent).unwrap();
        let (link, theirs) = (agent.join("settings.json.tmp"), home.path().join("notes"));
        std::fs::write(&theirs, "theirs").unwrap();
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert_eq!(std::fs::read_link(&link).unwrap(), theirs);
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "theirs");
        assert_eq!(
            std::fs::read_to_string(agent.join("settings.json")).unwrap(),
            r#"{"enabledModels":["proxenos/**"]}"#
        );
    }

    /// Settings that cannot be read do not end the launch: `run_setup` asserts
    /// that the setup succeeds. A folder in the file's place is such a case for
    /// every user, root too. The report's words show that the check for a regular
    /// file stopped it, the one that also keeps a link to `/dev/null` safe.
    #[cfg(unix)]
    #[test]
    fn unreadable_pi_settings_do_not_end_the_launch() {
        let home = tempfile::TempDir::new().unwrap();
        let settings = home.path().join(".pi/agent/settings.json");
        std::fs::create_dir_all(&settings).unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert!(settings.is_dir());
        assert!(home.path().join(".pi/agent/models.json").is_file());
        let stderr = std::fs::read_to_string(home.path().join("setup-stderr")).unwrap();
        assert!(
            stderr.contains("Pi settings left as they are: not a regular file"),
            "{stderr}"
        );
    }

    /// The settings file may be a link into a folder of the user's: the setup
    /// writes behind it and keeps the mode. A link to nothing is left alone, and
    /// the report says so.
    #[cfg(unix)]
    #[test]
    fn a_linked_pi_settings_file_stays_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::TempDir::new().unwrap();
        let agent = home.path().join(".pi/agent");
        std::fs::create_dir_all(&agent).unwrap();
        let (link, theirs) = (agent.join("settings.json"), home.path().join("pi.json"));
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        if run_setup(pi_broker_recipe(), "pi", None, home.path()).is_none() {
            return;
        }
        assert_eq!(std::fs::read_link(&link).unwrap(), theirs);
        assert!(!theirs.exists(), "a link to nothing is left alone");
        let stderr = std::fs::read_to_string(home.path().join("setup-stderr")).unwrap();
        assert!(
            stderr.contains("Pi settings left as they are: a link to nothing"),
            "{stderr}"
        );

        std::fs::write(&theirs, "").unwrap();
        std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o600)).unwrap();
        run_setup(pi_broker_recipe(), "pi", None, home.path()).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), theirs);
        assert_eq!(
            std::fs::read_to_string(&theirs).unwrap(),
            r#"{"enabledModels":["proxenos/**"]}"#
        );
        let mode = || std::fs::metadata(&theirs).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(), 0o600);
    }

    /// Q9 for the UNPINNED Claude Code: "latest" is the pin, asked of the
    /// registry, so a persisted install never freezes on its first version;
    /// an offline registry keeps a working install; a missing or torn one is
    /// reinstalled.
    #[cfg(unix)]
    #[test]
    fn the_claude_code_setup_tracks_the_registrys_latest() {
        use std::os::unix::fs::PermissionsExt;
        let run = |registry: Option<&str>, installed: Option<&str>| -> bool {
            let tmp = tempfile::TempDir::new().unwrap();
            let bin = tmp.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            let marker = tmp.path().join("installed");
            let write = |name: &str, body: String| {
                let path = bin.join(name);
                std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            };
            let view = match registry {
                Some(v) => format!("echo {v}"),
                None => "exit 1".to_string(),
            };
            write(
                "npm",
                format!(
                    "case \"$1\" in view) {view};; install) touch {};; esac",
                    marker.display()
                ),
            );
            if let Some(v) = installed {
                write("claude", format!("echo '{v} (Claude Code)'"));
            }
            let setup = claude_code_broker_recipe().setup_command.unwrap();
            let status = std::process::Command::new(&setup[0])
                .args(&setup[1..])
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .status()
                .unwrap();
            assert!(status.success());
            marker.exists()
        };
        assert!(
            !run(Some("2.1.0"), Some("2.1.0")),
            "latest installed: skipped"
        );
        assert!(
            run(Some("2.1.1"), Some("2.1.0")),
            "a newer release: installed"
        );
        assert!(
            !run(None, Some("2.1.0")),
            "registry offline, working install: kept"
        );
        assert!(run(Some("2.1.0"), None), "missing: installed");
        assert!(
            run(None, None),
            "missing and offline: the install is attempted"
        );
    }

    #[test]
    fn the_claude_code_setup_checks_before_it_installs() {
        let cc = claude_code_broker_recipe().setup_command.unwrap();
        assert_eq!(&cc[..2], ["sh", "-c"]);
        assert!(
            cc[2].starts_with(&format!("if {CLAUDE_CODE_IS_LATEST}; then")),
            "{}",
            cc[2]
        );
        assert!(
            cc[2].contains("else npm install -g @anthropic-ai/claude-code; fi"),
            "{}",
            cc[2]
        );
    }

    /// The documented `claude-code-api` shape: base-url override derives the
    /// matching egress destination (scheme-default port), the credential
    /// fills the flavor's API-key slot as `EnvInject`, and the result
    /// validates (the builder runs `validate()` itself).
    #[test]
    fn claude_code_api_variant_derives_destination_and_credential_slot() {
        let cred = CredentialId(Uuid::from_u128(7));
        let r = claude_code_variant(
            "claude-code-api",
            Some("https://api.anthropic.com"),
            Some("claude-haiku-4-5"),
            Some(cred),
        )
        .expect("the api variant must build");
        assert_eq!(r.name, "claude-code-api");
        assert_eq!(r.endpoint_config.base_url, "https://api.anthropic.com");
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("claude-haiku-4-5")
        );
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("api.anthropic.com") && d.ports == vec![443]),
            "the derived api.anthropic.com:443 destination must be present"
        );
        assert_eq!(
            r.credential_handles,
            vec![CredentialHandleRef {
                credential_id: cred,
                operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
                env_name: "ANTHROPIC_API_KEY".into(),
            }]
        );
        assert!(
            !r.extra_env
                .iter()
                .any(|e| e.name == "CLAUDE_CODE_MAX_CONTEXT_TOKENS"),
            "the local window is not claimed for a provider's models"
        );
    }

    /// The three brokered SEEDS and both registered variants request the VM,
    /// the only kind of sandbox that starts (ADR 0039).
    #[test]
    fn every_builder_requests_the_vm_floor() {
        for seed in seeded_recipes().map(|s| s.recipe) {
            assert_eq!(
                seed.kind_requested,
                SandboxKindRequest::NativeVm,
                "seed {} must request the VM floor",
                seed.name
            );
        }
        let registered =
            claude_code_variant("cc-api", Some("https://api.anthropic.com"), None, None)
                .expect("variant builds");
        assert_eq!(registered.kind_requested, SandboxKindRequest::NativeVm);
        let interactive = claude_code_interactive_broker_variant(
            "cc-interactive",
            None,
            CredentialId(Uuid::from_u128(9)),
        )
        .expect("interactive variant builds");
        assert_eq!(interactive.kind_requested, SandboxKindRequest::NativeVm);
    }

    /// An existing state dir holds these files: another name would seed its
    /// recipe a second time, and bring back one that the operator removed.
    #[test]
    fn the_seeds_keep_their_sentinels_and_their_order() {
        let seeds = seeded_recipes();
        assert_eq!(
            seeds.each_ref().map(|s| (s.sentinel, &*s.recipe.name)),
            [
                ("default-recipes-v2.seeded", "claude-code"),
                ("default-recipes-pi.seeded", "pi"),
                ("default-recipes-opencode.seeded", "opencode"),
            ]
        );
    }

    /// The v1.0/7.4 brokered seed: sentinel base URL, alias model default,
    /// setup+git-only egress (no inference destination — the channel is not
    /// egress), keyless, valid, and round-trippable.
    #[test]
    fn claude_code_broker_recipe_is_valid_and_brokered() {
        let r = claude_code_broker_recipe();
        r.validate().expect("the brokered seed must validate");
        assert_eq!(r.name, "claude-code");
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("proxenos/default"),
            "the Any alias is the out-of-box model default"
        );
        assert!(
            r.credential_handles.is_empty(),
            "brokered inference is keyless in-guest (the endpoint strips client auth)"
        );
        assert!(
            !r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("127.0.0.1")),
            "no inference egress destination — the channel is not egress"
        );
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("registry.npmjs.org")),
            "setup egress (npm) is kept"
        );
        assert_eq!(
            r.id,
            RecipeId(Uuid::from_u128(CLAUDE_CODE_BROKER_RECIPE_ID)),
            "the brokered seed carries its stable id"
        );
        let window: Vec<_> = r
            .extra_env
            .iter()
            .filter(|e| e.name == "CLAUDE_CODE_MAX_CONTEXT_TOKENS")
            .map(|e| e.value.as_str())
            .collect();
        assert_eq!(
            window,
            ["131072"],
            "the recipe itself holds the window, where its owner can see it"
        );
        let bytes = encode_recipe(&r).expect("encode");
        assert_eq!(decode_recipe(&bytes).expect("decode"), r);
    }

    /// (v1.0/phase-11) The shared brokered-harness egress policy
    /// (`harness_egress_policy` — `claude-code`, `pi`, AND `opencode` all use
    /// it) is a CLOSED setup/git-only allow-list. Pin its exact contents, assert
    /// no name under `github.com` is reachable (`future/0148`), and assert NO
    /// cloud inference host is reachable, so a future edit can't silently add
    /// an egress path to a cloud model: brokered inference rides the
    /// per-sandbox channel (never egress) and the endpoint strips client auth at
    /// ingress, so a cloud destination here would be a pointless, egress-shaped
    /// hole. (The live e2e proves the deny end-to-end; this is the cheap guard.)
    #[test]
    fn harness_egress_policy_is_a_closed_setup_only_allowlist() {
        let dests = harness_egress_policy().allowed_destinations;
        // Exactly the two setup/git hosts on 443 — nothing else.
        assert_eq!(
            dests.len(),
            2,
            "the brokered-harness allow-list is npm + the github.com apex only"
        );
        for host in ["registry.npmjs.org", "github.com"] {
            assert!(
                dests
                    .iter()
                    .any(|d| d.host_pattern.matches(host) && d.ports == vec![443]),
                "{host}:443 must be allowed (setup/git egress)"
            );
        }
        // future/0148: no name UNDER github.com is reachable. Egress enforces
        // host and port only (ADR 0037), so a `*.github.com:443` rule admits
        // `ssh.github.com:443` — GitHub's SSH-over-443 endpoint, which serves
        // github.com's host keys — and a brokered sandbox could sign in to
        // GitHub through a seat grant. The seeds' installs use none of these
        // (measured 2026-09-24).
        for host in [
            "ssh.github.com",
            "api.github.com",
            "codeload.github.com",
            "gist.github.com",
        ] {
            assert!(
                !dests.iter().any(|d| d.host_pattern.matches(host)),
                "{host} must NOT be in the brokered-harness egress allow-list"
            );
        }
        // The negative guard: no cloud inference endpoint is reachable, on any
        // port — brokered inference is not egress.
        for host in [
            "api.anthropic.com",
            "api.openai.com",
            "openrouter.ai",
            "generativelanguage.googleapis.com",
        ] {
            assert!(
                !dests.iter().any(|d| d.host_pattern.matches(host)),
                "{host} must NOT be in the brokered-harness egress allow-list"
            );
        }
    }

    /// `future/0144`: every recipe this crate builds — the three seeds, the
    /// registerable `hermes`, the registered variants — boots with a kernel
    /// command line the guest kernel keeps whole, on every VM backend and
    /// every role realization, brokering off and on. The kernel drops a long
    /// line's TRAILING tokens, the mount tokens, so a recipe or env entry that
    /// crosses the ceiling would boot without its mounts; this fails CI
    /// instead. The line is built by the backends' own assembly
    /// (`guest_kernel_cmdline`) with every channel wired, the worst case.
    #[test]
    fn every_built_recipe_fits_the_guest_kernel_command_line() {
        use crate::{LaunchParams, MountRealization, resolve_launch};
        use proxenos_sandbox::backend::cmdline::{
            GuestChannels, GuestCmdlineShape, guest_kernel_cmdline,
        };

        let abs = |p: &str| {
            if cfg!(windows) {
                PathBuf::from(format!("C:{}", p.replace('/', "\\")))
            } else {
                PathBuf::from(p)
            }
        };
        let mut recipes = vec![
            claude_code_broker_recipe(),
            pi_broker_recipe(),
            opencode_broker_recipe(),
            hermes_broker_recipe(),
            claude_code_variant(
                "claude-code-registered",
                None,
                Some("proxenos/default"),
                None,
            )
            .unwrap(),
            claude_code_interactive_broker_variant(
                "claude-code-interactive",
                None,
                CredentialId(Uuid::from_u128(9)),
            )
            .unwrap(),
        ];
        // The operator's `--agent-brokering` copies add the agent env.
        let brokered: Vec<HarnessRecipe> = recipes
            .iter()
            .map(|r| HarnessRecipe {
                agent_brokering: true,
                ..r.clone()
            })
            .collect();
        recipes.extend(brokered);

        // (Workspace, Harness) realization: AVF binds both; Firecracker and
        // HCS bind the workspace only when a path is supplied (byzantion/9.5),
        // and give the harness the recipe's image, or a tmpfs without
        // `allow_writable_binds`. The image also lowers Firecracker's ceiling.
        let realizations = [
            (MountRealization::HostBind, MountRealization::HostBind),
            (MountRealization::HostBind, MountRealization::GuestTmpfs),
            (MountRealization::GuestTmpfs, MountRealization::GuestTmpfs),
            (MountRealization::HostBind, MountRealization::GuestImage),
            (MountRealization::GuestTmpfs, MountRealization::GuestImage),
        ];
        let mut tightest: Option<(usize, String)> = None;
        for recipe in &recipes {
            for (ws, harness) in realizations {
                let mut host_paths = Vec::new();
                if ws == MountRealization::HostBind {
                    host_paths.push((MountRole::Workspace, abs("/home/operator/workspace")));
                }
                if harness == MountRealization::HostBind {
                    host_paths.push((MountRole::Harness, abs("/home/operator/harness")));
                }
                let spec = resolve_launch(
                    recipe,
                    &LaunchParams {
                        host_paths,
                        harness_image: Some(abs("/c/rid/harness_image")),
                    },
                    |role| match role {
                        MountRole::Workspace => ws,
                        MountRole::Harness => harness,
                    },
                )
                .expect("resolves")
                .spec;
                for shape in [
                    GuestCmdlineShape::Firecracker,
                    GuestCmdlineShape::MacOsVm,
                    GuestCmdlineShape::WindowsVm,
                ] {
                    // HCS refuses agent brokering outright (a typed
                    // FeatureUnsupported, not a length question).
                    if shape == GuestCmdlineShape::WindowsVm && recipe.agent_brokering {
                        continue;
                    }
                    let channels = GuestChannels {
                        egress: true,
                        inference: true,
                        agent: recipe.agent_brokering,
                    };
                    let line = guest_kernel_cmdline(shape, &spec, channels).unwrap_or_else(|e| {
                        panic!(
                            "{} ({ws:?}/{harness:?}) on {shape:?} must fit the guest kernel's \
                             command line: {e}",
                            recipe.name
                        )
                    });
                    let image = harness == MountRealization::GuestImage;
                    let headroom = shape.cmdline_ceiling(image) - line.len();
                    if tightest.as_ref().is_none_or(|(h, _)| headroom < *h) {
                        tightest = Some((
                            headroom,
                            format!("{} ({ws:?}/{harness:?}) on {shape:?}", recipe.name),
                        ));
                    }
                }
            }
        }
        // The measured headroom, for whoever next grows a recipe's env.
        let (headroom, which) = tightest.expect("at least one line");
        eprintln!("tightest built-recipe guest command line: {which}, {headroom} bytes to spare");
    }

    /// A broker-targeted variant derives NO egress destination and refuses a
    /// credential (the endpoint strips client auth — a launch-issued key
    /// would be pointless exposure).
    #[test]
    fn broker_variant_rules() {
        let r = claude_code_variant("cc-broker", Some("proxenos://broker"), None, None)
            .expect("a broker variant must build");
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert!(
            !r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("127.0.0.1")),
            "no derived inference destination for the broker sentinel"
        );
        assert_eq!(
            r.extra_env,
            claude_code_broker_recipe().extra_env,
            "a brokered variant keeps the built-in recipe's entries, the window too"
        );
        assert!(matches!(
            claude_code_variant(
                "cc-broker",
                Some("proxenos://broker"),
                None,
                Some(CredentialId(Uuid::from_u128(7))),
            ),
            Err(RecipeError::InvalidDescriptor(_))
        ));
    }

    /// The interactive-broker variant (v1.0/0.10.5, `future/0030`): stays
    /// brokered (broker URL + the `proxenos/default` alias → local inference)
    /// BUT adds the two startup-preflight egress hosts and the
    /// `ANTHROPIC_API_KEY` credential slot — the narrow exception to the
    /// brokered-recipe-takes-no-credential rule.
    #[test]
    fn claude_code_interactive_broker_variant_brokers_with_preflight_and_key() {
        let cred = CredentialId(Uuid::from_u128(9));
        let r = claude_code_interactive_broker_variant("claude-code-interactive", None, cred)
            .expect("the interactive broker variant must build");
        assert_eq!(r.name, "claude-code-interactive");
        // Still brokered: local inference via the per-sandbox channel + alias.
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("proxenos/default"),
            "inference stays brokered to a local pool via the Any alias"
        );
        assert_eq!(
            r.extra_env,
            claude_code_broker_recipe().extra_env,
            "a brokered variant keeps the built-in recipe's entries, the window too"
        );
        // The two hardcoded startup-preflight hosts are allowed (HTTPS:443) on
        // top of the npm + github.com base.
        for host in ["api.anthropic.com", "platform.claude.com"] {
            assert!(
                r.network_policy
                    .allowed_destinations
                    .iter()
                    .any(|d| d.host_pattern.matches(host) && d.ports == vec![443]),
                "{host}:443 preflight egress must be present"
            );
        }
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("registry.npmjs.org")),
            "npm setup egress is kept"
        );
        // The API key fills the flavor's key slot (for claude's own auth gate).
        assert_eq!(
            r.credential_handles,
            vec![CredentialHandleRef {
                credential_id: cred,
                operation: CredentialOperation::EnvInject("ANTHROPIC_API_KEY".into()),
                env_name: "ANTHROPIC_API_KEY".into(),
            }]
        );
        // A model pin rides through.
        let pinned =
            claude_code_interactive_broker_variant("ci", Some("proxenos/large"), cred).unwrap();
        assert_eq!(
            pinned.endpoint_config.model_override.as_deref(),
            Some("proxenos/large")
        );
    }

    /// Explicit ports ride through; a non-http(s) scheme is a typed error.
    #[test]
    fn variant_base_url_port_and_scheme_rules() {
        let r = claude_code_variant("v", Some("http://127-0-0-1.nip.io:8000"), None, None)
            .expect("explicit-port http base must build");
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.ports == vec![8000]),
            "the explicit port must be derived"
        );
        assert!(matches!(
            claude_code_variant("v", Some("ftp://example.com"), None, None),
            Err(RecipeError::InvalidDescriptor(_))
        ));
    }

    /// (v1.0/phase-11) The brokered `pi` seed: the OpenAI-compatible brokered
    /// shape — sentinel base URL, `OpenAiCompatible` flavor, the alias model
    /// default, setup+git-only egress (no inference destination — the channel is
    /// not egress), keyless, valid, stable id, and round-trippable.
    #[test]
    fn pi_broker_recipe_is_valid_and_brokered() {
        let r = pi_broker_recipe();
        r.validate().expect("the pi seed must validate");
        assert_eq!(r.name, "pi");
        assert_eq!(r.entrypoint, vec!["pi".to_string()]);
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert_eq!(
            r.endpoint_config.api_flavor,
            ApiFlavor::OpenAiCompatible,
            "pi speaks the OpenAI chat-completions protocol"
        );
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("proxenos/default"),
            "the Any alias is the out-of-box model default"
        );
        assert!(
            r.credential_handles.is_empty(),
            "brokered inference is keyless in-guest (the endpoint strips client auth)"
        );
        assert!(
            !r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("127.0.0.1")),
            "no inference egress destination — brokered inference is not egress"
        );
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("registry.npmjs.org")),
            "setup egress (npm) is kept"
        );
        assert_eq!(
            r.id,
            RecipeId(Uuid::from_u128(PI_BROKER_RECIPE_ID)),
            "the pi seed carries its stable id"
        );
        // The workspace + harness mounts mirror the Claude Code shape.
        assert!(
            r.mount_spec
                .iter()
                .any(|m| m.role == MountRole::Workspace && m.read_write)
        );
        assert!(
            r.mount_spec
                .iter()
                .any(|m| m.role == MountRole::Harness && m.read_write)
        );
        let bytes = encode_recipe(&r).expect("encode");
        assert_eq!(decode_recipe(&bytes).expect("decode"), r);
    }

    /// Pi reads its endpoint from `~/.pi/agent/models.json`, NOT
    /// `OPENAI_BASE_URL` — so the `setup_command` writes that config BEFORE the
    /// npm install, and writes it by ENUMERATING the broker's routable set
    /// rather than baking one model. Pin the shell shape and the load-bearing
    /// tokens so a refactor can't silently turn the config write back into a
    /// literal (which would point every launched Pi at the wrong endpoint) or
    /// re-pin it to a single model (which is the whole regression this guards).
    #[test]
    fn pi_setup_command_enumerates_models_from_the_broker() {
        let r = pi_broker_recipe();
        let setup = r.setup_command.expect("pi has a setup command");
        // A single `sh -c <script>` argv (not a bare npm argv).
        assert_eq!(setup[0], "sh");
        assert_eq!(setup[1], "-c");
        let script = &setup[2];
        // Writes Pi's config at the documented path, via node -e.
        assert!(
            script.contains("$HOME/.pi/agent"),
            "must create Pi's config dir: {script}"
        );
        assert!(
            script.contains("/.pi/agent/models.json"),
            "must write Pi's models.json: {script}"
        );
        assert!(
            script.contains("node -e '") && script.ends_with('\n'),
            "the config is generated by `node -e '<js>'`: {script}"
        );
        // The enumeration is the point: the model list comes from the broker's
        // own /models, and the endpoint/key/model come from the injected env at
        // RUNTIME (process.env), never a baked literal.
        assert!(
            script.contains("fetch(base+\"/models\""),
            "the model list must be enumerated from the broker: {script}"
        );
        assert!(
            script.contains("process.env.OPENAI_BASE_URL")
                && script.contains("process.env.OPENAI_API_KEY")
                && script.contains("process.env.OPENAI_MODEL"),
            "endpoint/key/fallback-model must be read from the injected env: {script}"
        );
        assert!(
            script.contains("\\\"openai-completions\\\"") || script.contains("openai-completions"),
            "Pi's OpenAI-compatible provider type: {script}"
        );
        // The fallback arm keeps a failed fetch from failing the launch, and
        // says so on stderr (the launch's setup_report captures it) — a silent
        // one-entry config is indistinguishable from a one-model fleet.
        assert!(
            script.contains("w([fb]);})") && script.contains("console.error"),
            "a failed fetch must fall back to the pinned model AND report it: {script}"
        );
        // The declared default leads Pi's picker, whatever the endpoint
        // returned first.
        assert!(
            script.contains("w([fb].concat(ids.filter(id=>id!==fb)))"),
            "the $OPENAI_MODEL default must lead the list, de-duplicated: {script}"
        );
        // The fetch is bounded — an accepted-but-unanswered connection must not
        // stall the launch for undici's 300s default.
        assert!(
            script.contains("AbortSignal.timeout("),
            "the enumeration fetch must carry a timeout: {script}"
        );
        // Written with fs.writeFileSync — never `>` redirection, which would
        // let a crashing node leave a truncated config behind.
        assert!(
            script.contains("fs.writeFileSync"),
            "config must be written by node, not shell redirection: {script}"
        );
        assert!(
            !script.contains("> \"$HOME/.pi/agent/models.json\""),
            "no shell redirection into the config: {script}"
        );
        // The pinned package is installed after the config is written.
        assert!(
            script.contains(PI_NPM_PACKAGE) && script.contains("--ignore-scripts"),
            "the pinned Pi package installs with --ignore-scripts: {script}"
        );
        let (cfg_idx, npm_idx) = (
            script.find("models.json").unwrap(),
            script.find("npm install").unwrap(),
        );
        assert!(cfg_idx < npm_idx, "config is written before the install");
    }

    /// `PI_MODELS_JS` is delivered as `node -e '<js>'`, so a single quote
    /// anywhere in it would terminate the shell string and split the program
    /// into garbage argv. This is the one shape rule that a well-meaning
    /// readability edit (swapping `"` for `'`) would break, and it would break
    /// it at LAUNCH time on an operator's machine, not in CI — so pin it here.
    #[test]
    fn pi_models_js_is_single_quote_free() {
        assert!(
            !PI_MODELS_JS.contains('\''),
            "PI_MODELS_JS must contain no single quote; it is embedded in \
             `node -e '<js>'`: {PI_MODELS_JS}"
        );
        // And the embedding really is single-quoted, so the rule stays relevant.
        let setup = pi_broker_recipe().setup_command.expect("setup");
        assert!(setup[2].contains(&format!("node -e '{PI_MODELS_JS}'")));
    }

    /// (v1.0/phase-11) The real `pi_broker_recipe` resolves to the OpenAI env
    /// trio with the broker sentinel translated to the in-guest pump's `/v1`
    /// base, the keyless placeholder, and the per-sandbox inference channel
    /// mounted (brokered). This is the end-to-end check that the SEEDED recipe —
    /// not a fixture — produces a working brokered OpenAI launch.
    #[test]
    fn pi_recipe_resolves_to_brokered_openai_env() {
        use crate::{KEYLESS_LOCAL_API_KEY, LaunchParams, MountRealization, resolve_launch};
        use proxenos_sandbox::inference::INFERENCE_GUEST_ADDR;
        use proxenos_sandbox::{EnvValue, Mount};

        // Platform-absolute host paths (a unix-style "/h" is not
        // absolute on Windows, and resolve_launch validates it).
        let abs = |p: &str| {
            if cfg!(windows) {
                PathBuf::from(format!("C:{}", p.replace('/', "\\")))
            } else {
                PathBuf::from(p)
            }
        };
        let params = LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, abs("/h/proj")),
                (MountRole::Harness, abs("/h/harness")),
            ],
            harness_image: None,
        };
        let resolved = resolve_launch(&pi_broker_recipe(), &params, |_| MountRealization::HostBind)
            .expect("pi resolves");
        let env = |name: &str| {
            resolved.spec.env.iter().find(|e| e.name == name).map(|e| {
                let EnvValue::Literal(v) = &e.value else {
                    panic!("recipe env is Literal")
                };
                v.clone()
            })
        };
        assert_eq!(
            env("OPENAI_BASE_URL").as_deref(),
            Some(format!("http://{INFERENCE_GUEST_ADDR}/v1").as_str()),
            "OpenAI flavor: the /v1 base, translated from the broker sentinel"
        );
        assert_eq!(
            env("OPENAI_API_KEY").as_deref(),
            Some(KEYLESS_LOCAL_API_KEY)
        );
        assert_eq!(env("OPENAI_MODEL").as_deref(), Some("proxenos/default"));
        assert!(
            !resolved.spec.env.iter().any(|e| matches!(
                &e.value, EnvValue::Literal(v) if v.contains("proxenos://")
            )),
            "the sentinel string never reaches the guest env"
        );
        assert!(
            resolved.spec.mounts.contains(&Mount::InferenceSocket),
            "a broker-targeted recipe gets the per-sandbox inference channel"
        );
    }

    /// (v1.0/phase-11) The `opencode` recipe: the same OpenAI-compatible brokered
    /// shape as `pi` (it shares `openai_broker_recipe`) — brokered, keyless, the
    /// alias model, no inference destination, valid, stable id, round-trippable.
    /// Seeded at the v1.0/phase-11 close (its local tool-calling was validated live
    /// in an AVF sandbox 2026-06-25); this pins the descriptor.
    #[test]
    fn opencode_broker_recipe_is_valid_and_brokered() {
        let r = opencode_broker_recipe();
        r.validate().expect("the opencode recipe must validate");
        assert_eq!(r.name, "opencode");
        assert_eq!(r.entrypoint, vec!["opencode".to_string()]);
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert_eq!(r.endpoint_config.api_flavor, ApiFlavor::OpenAiCompatible);
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("proxenos/default")
        );
        assert!(
            r.credential_handles.is_empty(),
            "brokered inference is keyless in-guest"
        );
        assert!(
            !r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("127.0.0.1")),
            "no inference egress destination — brokered inference is not egress"
        );
        assert!(
            r.network_policy
                .allowed_destinations
                .iter()
                .any(|d| d.host_pattern.matches("registry.npmjs.org")),
            "setup egress (npm) is kept — OpenCode installs a native binary from the npm registry"
        );
        assert_eq!(
            r.id,
            RecipeId(Uuid::from_u128(OPENCODE_BROKER_RECIPE_ID)),
            "the opencode recipe carries its stable id"
        );
        let bytes = encode_recipe(&r).expect("encode");
        assert_eq!(decode_recipe(&bytes).expect("decode"), r);
    }

    /// (v1.0/phase-11) OpenCode reads its endpoint from
    /// `~/.config/opencode/opencode.json`, NOT `OPENAI_BASE_URL` — so the setup
    /// writes that config from the injected env via a heredoc, then installs.
    /// Crucially OpenCode's install is NOT `--ignore-scripts` (the postinstall
    /// stages its native binary), and OpenCode's own `{env:OPENAI_API_KEY}` ref
    /// is written verbatim (it has no `$`, so the heredoc leaves it intact).
    #[test]
    fn opencode_setup_command_writes_config_from_env() {
        let r = opencode_broker_recipe();
        let setup = r.setup_command.expect("opencode has a setup command");
        assert_eq!(setup[0], "sh");
        assert_eq!(setup[1], "-c");
        let script = &setup[2];
        assert!(
            script.contains("$HOME/.config/opencode/opencode.json"),
            "writes opencode.json at the documented path: {script}"
        );
        assert!(
            script.contains("\"baseURL\":\"$OPENAI_BASE_URL\""),
            "baseURL must expand from the injected env: {script}"
        );
        assert!(
            script.contains("\"@ai-sdk/openai-compatible\""),
            "OpenCode's OpenAI-compatible custom provider: {script}"
        );
        assert!(
            script.contains("{env:OPENAI_API_KEY}"),
            "OpenCode's own env-ref is written verbatim (survives the heredoc): {script}"
        );
        assert!(
            script.contains(OPENCODE_NPM_PACKAGE),
            "the pinned OpenCode package is installed: {script}"
        );
        assert!(
            !script.contains("--ignore-scripts"),
            "OpenCode's postinstall stages its native binary — must NOT ignore scripts: {script}"
        );
    }

    /// The `hermes` recipe: the OpenAI-compatible brokered shape Pi and
    /// OpenCode share — brokered, keyless, the alias model, the VM floor,
    /// both mounts read-write, a stable id, and round-trippable.
    #[test]
    fn hermes_broker_recipe_is_valid_and_brokered() {
        let r = hermes_broker_recipe();
        r.validate().expect("the hermes recipe must validate");
        assert_eq!(r.name, "hermes");
        assert_eq!(r.entrypoint, vec!["hermes".to_string()]);
        assert_eq!(r.endpoint_config.base_url, crate::types::BROKER_BASE_URL);
        assert_eq!(r.endpoint_config.api_flavor, ApiFlavor::OpenAiCompatible);
        assert_eq!(
            r.endpoint_config.model_override.as_deref(),
            Some("proxenos/default")
        );
        assert!(
            r.credential_handles.is_empty(),
            "brokered inference is keyless in-guest"
        );
        assert_eq!(
            r.kind_requested,
            SandboxKindRequest::NativeVm,
            "the builder requests the VM"
        );
        assert_eq!(
            r.id,
            RecipeId(Uuid::from_u128(HERMES_BROKER_RECIPE_ID)),
            "the hermes recipe carries its stable id"
        );
        for role in [MountRole::Workspace, MountRole::Harness] {
            assert!(
                r.mount_spec.iter().any(|m| m.role == role && m.read_write),
                "{role:?} must be mounted read-write"
            );
        }
        let bytes = encode_recipe(&r).expect("encode");
        assert_eq!(decode_recipe(&bytes).expect("decode"), r);
    }

    /// The egress list is EXACTLY the hosts the install used in the
    /// 2026-09-24 probe — the brokered base's npm row is gone, and neither the
    /// hosts the probe never used nor the ones it denied on purpose are
    /// reachable. GitHub is `github.com` + `api.github.com` exactly, never a
    /// `*.github.com` glob: that wildcard admits `ssh.github.com:443`, where
    /// agent brokering plus a seat's GitHub grant would sign the operator in.
    /// Brokered inference is not egress, so no cloud inference host is either.
    #[test]
    fn hermes_egress_is_exactly_the_install_hosts() {
        let dests = hermes_broker_recipe().network_policy.allowed_destinations;
        let expected: Vec<AllowedDestination> = [
            "astral.sh",
            "releases.astral.sh",
            "github.com",
            "api.github.com",
            "pypi.org",
            "files.pythonhosted.org",
        ]
        .into_iter()
        .map(|host| {
            AllowedDestination::new(
                DnsHostPattern::parse(host).expect("valid host"),
                vec![443],
                vec![Protocol::Https],
            )
            .expect("valid destination")
        })
        .collect();
        assert_eq!(dests, expected);
        for host in [
            // GitHub's SSH-over-443 endpoint: with agent brokering and a seat
            // grant for GitHub userauth, reaching it would let an agent sign
            // in to GitHub as the operator.
            "ssh.github.com",
            "gist.github.com",
            "codeload.github.com",
            "registry.npmjs.org",
            "objects.githubusercontent.com",
            "hermes-agent.nousresearch.com",
            "nodejs.org",
            "duckduckgo.com",
            "api.openai.com",
            "api.anthropic.com",
            "openrouter.ai",
            "inference-api.nousresearch.com",
        ] {
            assert!(
                !dests.iter().any(|d| d.host_pattern.matches(host)),
                "{host} must NOT be in the hermes egress allow-list"
            );
        }
    }

    /// The setup installs ONCE — guarded on the launcher, which the `path`
    /// stage writes last — from the pinned tag's own installer, and rewrites
    /// the config on EVERY launch, after the install. Pins the shell shape and
    /// each load-bearing token: a refactor that moved the config step inside
    /// the guard would stop repointing an installed Hermes at the broker, and
    /// one that dropped `--dir` would install onto the read-only rootfs.
    #[test]
    fn hermes_setup_installs_once_then_rewrites_the_config_every_launch() {
        let setup = hermes_broker_recipe()
            .setup_command
            .expect("hermes has a setup command");
        assert_eq!(setup[..2], ["sh", "-c"]);
        let script = &setup[2];
        assert!(script.starts_with("set -e\n"), "fail loudly: {script}");
        assert!(
            script.contains("if [ ! -x /harness/.local/bin/hermes ]; then\n"),
            "the install is guarded on the launcher: {script}"
        );
        // A clone lands under its final name only once complete.
        assert!(
            script.contains(&format!(
                "git clone --depth 1 --branch {HERMES_GIT_TAG} \
                 https://github.com/NousResearch/hermes-agent.git /harness/hermes-agent.partial\n"
            )),
            "the pinned tag is cloned into a scratch dir: {script}"
        );
        assert!(
            script.contains("mv /harness/hermes-agent.partial /harness/hermes-agent\n"),
            "the clone is renamed into place on success: {script}"
        );
        // The installer is the tag's own copy, never a fetched script.
        assert!(
            script.contains(
                "bash /harness/hermes-agent/scripts/install.sh --dir /harness/hermes-agent \
                 --hermes-home \"$HERMES_HOME\" --non-interactive --stage \"$stage\"\n"
            ),
            "the checkout's installer runs with --dir (the root-layout override): {script}"
        );
        assert!(
            !script.contains("curl") && !script.contains("nousresearch.com"),
            "no installer is fetched: {script}"
        );
        // Four stages, `path` last so the guard means "install completed".
        assert!(
            script.contains("for stage in venv python-deps config path; do\n"),
            "the stage sequence: {script}"
        );
        for skipped in ["prerequisites", "repository", "node-deps"] {
            assert!(
                !script.contains(skipped),
                "the {skipped} stage must not run: {script}"
            );
        }
        // The config step runs AFTER the guard closes, on every launch, with
        // the install's own venv Python.
        let guard_end = script.find("\nfi\n").expect("the install guard closes");
        let config = script
            .find("/harness/hermes-agent/venv/bin/python -c '")
            .expect("the config step runs the venv's Python");
        assert!(
            guard_end < config,
            "config runs outside the guard: {script}"
        );
        assert!(
            script.ends_with(&format!("-c '{HERMES_CONFIG_PY}'\n")),
            "the config program is the last step: {script}"
        );
    }

    /// Hermes's `ControlMaster` sockets must land on tmpfs: virtio-fs refuses
    /// the `link()` OpenSSH uses to put a master's socket in place. Pins the
    /// symlink into the guest's `/run`, made on EVERY launch (outside the
    /// install guard, since `/run` is fresh per VM), before Hermes can run, and
    /// with `TMPDIR` left on the harness mount.
    #[test]
    fn hermes_ssh_control_dir_is_a_symlink_into_guest_tmpfs() {
        let r = hermes_broker_recipe();
        let script = &r.setup_command.expect("hermes has a setup command")[2];
        let guard_end = script.find("\nfi\n").expect("the install guard closes");
        let mkdir = script
            .find("\nmkdir -p /run/hermes-ssh\n")
            .expect("the tmpfs dir is made");
        let link = script
            .find(
                "\n[ -L /harness/hermes-ssh ] || { rm -rf /harness/hermes-ssh; \
                 ln -s /run/hermes-ssh /harness/hermes-ssh; }\n",
            )
            .expect("the control dir is a symlink into /run");
        let config = script
            .find("/harness/hermes-agent/venv/bin/python -c '")
            .expect("the config step");
        assert!(
            guard_end < mkdir && mkdir < link && link < config,
            "every launch, after the install, before the config: {script}"
        );
        assert!(
            r.extra_env
                .iter()
                .any(|e| e.name == "TMPDIR" && e.value == "/harness"),
            "TMPDIR stays on the harness mount"
        );
    }

    /// `HERMES_CONFIG_PY` reads the endpoint from the injected env at RUNTIME
    /// and rewrites only the recipe-owned keys, atomically. Pins the tokens a
    /// well-meaning edit could break: a baked literal instead of `os.environ`
    /// (the file and the env diverge), a lost `json.dumps` (a model id with a
    /// quote corrupts the YAML), or a direct write (a crash truncates the
    /// operator's config).
    #[test]
    fn hermes_config_py_rewrites_the_recipe_owned_keys_from_env() {
        let py = HERMES_CONFIG_PY;
        for token in [
            "os.environ[\"HERMES_HOME\"]",
            "\"default\": json.dumps(os.environ[\"OPENAI_MODEL\"])",
            "\"base_url\": json.dumps(os.environ[\"OPENAI_BASE_URL\"])",
            "\"provider\": json.dumps(\"custom\")",
            "\"api_key\": json.dumps(\"\")",
            "\"context_length\": \"131072\"",
            "\"terminal\": {\"cwd\": json.dumps(\"/workspace\")}",
            "/harness/hermes-agent/cli-config.yaml.example",
            "os.chmod(tmp, 0o600)",
            "os.replace(tmp, path)",
        ] {
            assert!(py.contains(token), "missing {token}: {py}");
        }
        assert!(
            !py.contains("OPENAI_API_KEY"),
            "keyless: the placeholder key is not written into the config: {py}"
        );
    }

    /// `terminal.cwd` is a DEFAULT, not an override: the program writes
    /// `/workspace` only while the key is absent or holds one of Hermes's
    /// placeholders, and keeps any other value. Hermes applies `terminal.cwd`
    /// to its SSH backend as the REMOTE directory, so re-asserting it would
    /// break an operator's SSH setup on every relaunch. Pins the gate and the
    /// placeholder set; the five `model` keys stay unconditional (the gate
    /// passes every key but `cwd`).
    #[test]
    fn hermes_terminal_cwd_is_a_default_not_an_override() {
        let py = HERMES_CONFIG_PY;
        for token in [
            "def owned(key, rest):\n    if key != \"cwd\":\n        return True\n",
            "in (\"\", \".\", \"auto\", \"cwd\")",
            "            if owned(key.group(1), key.group(2)):\n                line = ",
        ] {
            assert!(py.contains(token), "missing {token:?}: {py}");
        }
    }

    /// `HERMES_CONFIG_PY` is embedded as `python -c '<py>'`, so one single
    /// quote would end the shell string — and the failure would surface at
    /// LAUNCH on an operator's machine, not in CI. Pi's rule, pinned the same
    /// way.
    #[test]
    fn hermes_config_py_is_single_quote_free() {
        assert!(
            !HERMES_CONFIG_PY.contains('\''),
            "HERMES_CONFIG_PY must contain no single quote: {HERMES_CONFIG_PY}"
        );
        let setup = hermes_broker_recipe().setup_command.expect("setup");
        assert!(setup[2].contains(&format!("-c '{HERMES_CONFIG_PY}'")));
    }

    /// The script's hard-coded guest paths must sit on the recipe's own
    /// mounts: the install and `HERMES_HOME` on the harness mount (persistent,
    /// writable), `terminal.cwd` on the workspace mount. A mount rename (the
    /// v1.0/8.6 `/work` → `/harness` precedent) must break this test, not the
    /// launch.
    #[test]
    fn hermes_paths_sit_on_the_recipe_mounts() {
        let r = hermes_broker_recipe();
        let guest = |role: MountRole| {
            r.mount_spec
                .iter()
                .find(|m| m.role == role)
                .map(|m| m.guest_path.to_string_lossy().into_owned())
                .expect("mounted")
        };
        let (harness, workspace) = (guest(MountRole::Harness), guest(MountRole::Workspace));
        let script = &r.setup_command.clone().expect("setup")[2];
        for path in [
            "/.local/bin/hermes",
            "/hermes-agent.partial",
            "/hermes-agent/scripts/install.sh",
            "/hermes-agent/venv/bin/python",
        ] {
            assert!(
                script.contains(&format!("{harness}{path}")),
                "{path} must be under the harness mount ({harness}): {script}"
            );
        }
        assert!(HERMES_CONFIG_PY.contains(&format!("\"{harness}/hermes-agent/")));
        assert!(HERMES_CONFIG_PY.contains(&format!("json.dumps(\"{workspace}\")")));
        let env = |name: &str| {
            r.extra_env
                .iter()
                .find(|e| e.name == name)
                .map(|e| e.value.clone())
                .unwrap_or_else(|| panic!("{name} is set"))
        };
        assert_eq!(env("HOME"), harness);
        assert!(env("HERMES_HOME").starts_with(&format!("{harness}/")));
        assert!(env("PATH").starts_with(&format!("{harness}/.local/bin:")));
    }

    /// The real `hermes_broker_recipe` resolves to the OpenAI env trio with the
    /// broker sentinel translated to the in-guest pump's `/v1` base, the
    /// keyless placeholder, `HERMES_HOME`, and the per-sandbox inference
    /// channel — and no `ANTHROPIC_*` var at all (Hermes speaks the OpenAI
    /// flavor only).
    #[test]
    fn hermes_recipe_resolves_to_brokered_openai_env() {
        use crate::{KEYLESS_LOCAL_API_KEY, LaunchParams, MountRealization, resolve_launch};
        use proxenos_sandbox::inference::INFERENCE_GUEST_ADDR;
        use proxenos_sandbox::{EnvValue, Mount};

        // Platform-absolute host paths (a unix-style "/h" is not absolute on
        // Windows, and resolve_launch validates it).
        let abs = |p: &str| {
            if cfg!(windows) {
                PathBuf::from(format!("C:{}", p.replace('/', "\\")))
            } else {
                PathBuf::from(p)
            }
        };
        let params = LaunchParams {
            host_paths: vec![
                (MountRole::Workspace, abs("/h/proj")),
                (MountRole::Harness, abs("/h/harness")),
            ],
            harness_image: None,
        };
        let resolved = resolve_launch(&hermes_broker_recipe(), &params, |_| {
            MountRealization::HostBind
        })
        .expect("hermes resolves");
        let env = |name: &str| {
            resolved.spec.env.iter().find(|e| e.name == name).map(|e| {
                let EnvValue::Literal(v) = &e.value else {
                    panic!("recipe env is Literal")
                };
                v.clone()
            })
        };
        assert_eq!(
            env("OPENAI_BASE_URL").as_deref(),
            Some(format!("http://{INFERENCE_GUEST_ADDR}/v1").as_str())
        );
        assert_eq!(
            env("OPENAI_API_KEY").as_deref(),
            Some(KEYLESS_LOCAL_API_KEY)
        );
        assert_eq!(env("OPENAI_MODEL").as_deref(), Some("proxenos/default"));
        assert_eq!(env("HERMES_HOME").as_deref(), Some("/harness/.hermes"));
        assert!(
            !resolved
                .spec
                .env
                .iter()
                .any(|e| e.name.starts_with("ANTHROPIC_")),
            "no Anthropic var reaches a Hermes guest"
        );
        assert_eq!(
            env("npm_config_prefix"),
            None,
            "no Node step, no npm prefix"
        );
        assert!(
            resolved.spec.mounts.contains(&Mount::InferenceSocket),
            "a broker-targeted recipe gets the per-sandbox inference channel"
        );
    }
}
