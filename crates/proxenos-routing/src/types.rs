// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Routing domain types (v1.0/phase-6 milestone 6.1).
//!
//! The request/decision/explanation types the engine (6.2) produces, the
//! [`RouteAlias`] operator-config object and its deterministic [`resolve`]
//! function, and the [`PolicyPreset`] presets behind the scorer seam. Storage
//! (the `store` module) and audit live behind [`crate::registry_impl`]; class
//! derivation in [`crate::derive`].

use proxenos_pools::Modality;
use proxenos_pools::types::{capability_class_from_str, capability_class_str};
use proxenos_pools::{BackendKind, CapabilityClass};
use proxenos_types::{PoolId, Requestor};
use std::collections::{BTreeMap, BTreeSet};

use crate::error::RoutingError;

// =============================================================================
// Policy presets (the scorer seam — decision 5)
// =============================================================================

/// A routing-policy preset: a named weight table over the six scoring factors
/// (residency, locality, cost, throughput, headroom, capability). The engine
/// (6.2) realizes each as a documented weight table behind the [`RouteScorer`]
/// trait (the `future/0017` seam — see [`crate::scorer`] for the tables).
/// `HostedOnlyWhenFlagged` from the README sketch is retired — the hosted gate
/// is structural (decision 1), not a policy.
///
/// [`RouteScorer`]: crate::RouteScorer
///
/// `#[non_exhaustive]`: strategos and later phases may add presets; the
/// in-crate `match`es stay exhaustive, downstream consumers carry a wildcard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PolicyPreset {
    /// Prefer local-sovereignty pools (the default).
    #[default]
    PreferLocal,
    /// Prefer the highest measured throughput.
    PreferFastest,
    /// Prefer the lowest cost vector.
    PreferCheapest,
    /// Prefer the largest-capability model that still fits the request.
    PreferLargestModel,
}

/// The append-only discriminant string for a [`PolicyPreset`] (row data +
/// audit BLOBs). Renaming one is forbidden by the audit-stability invariant.
pub fn policy_preset_str(p: PolicyPreset) -> &'static str {
    match p {
        PolicyPreset::PreferLocal => "prefer_local",
        PolicyPreset::PreferFastest => "prefer_fastest",
        PolicyPreset::PreferCheapest => "prefer_cheapest",
        PolicyPreset::PreferLargestModel => "prefer_largest_model",
    }
}

/// Parse a [`PolicyPreset`] discriminant. Errors on an unknown value (DB
/// corruption / schema drift, never a value this code writes).
pub fn policy_preset_from_str(s: &str) -> Result<PolicyPreset, RoutingError> {
    match s {
        "prefer_local" => Ok(PolicyPreset::PreferLocal),
        "prefer_fastest" => Ok(PolicyPreset::PreferFastest),
        "prefer_cheapest" => Ok(PolicyPreset::PreferCheapest),
        "prefer_largest_model" => Ok(PolicyPreset::PreferLargestModel),
        _ => Err(RoutingError::InvalidEncoding(
            "unknown policy preset discriminant",
        )),
    }
}

// =============================================================================
// Route aliases (decision 2)
// =============================================================================

/// What a [`RouteAlias`] points at: a capability-class floor, an exact model,
/// or any routable pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasTarget {
    /// A capability-class floor (class-floored selection, unclassified excluded).
    Class(CapabilityClass),
    /// An exact `model_variant_id` (bypasses class entirely).
    Model(String),
    /// **Any** routable pool (v1.0/7.4): no class floor at all — a *policy*
    /// statement ("my best available"), not a capability statement. Every
    /// routable pool is target-eligible, including unclassified ones; the
    /// other hard filters (flavor, context, modality, the fail-closed
    /// hosted gate) and the preset's ranking still apply. Declaring no
    /// floor claims no capability from absent information, so the
    /// conservative-routing invariant ("unclassified never matches a class
    /// *floor*") is untouched by construction. The seeded
    /// `proxenos/default` alias is this kind — what the seeded
    /// `claude-code` recipe routes through out-of-box.
    Any,
}

impl AliasTarget {
    /// The append-only `target_kind` storage/audit discriminant.
    pub fn kind_str(&self) -> &'static str {
        match self {
            AliasTarget::Class(_) => "class",
            AliasTarget::Model(_) => "model",
            AliasTarget::Any => "any",
        }
    }

    /// The `target_value` column: the class discriminant (reusing the pool
    /// registry's canonical strings), the model id, or empty (`Any` carries
    /// no value).
    pub fn value_str(&self) -> String {
        match self {
            AliasTarget::Class(c) => capability_class_str(*c).to_string(),
            AliasTarget::Model(m) => m.clone(),
            AliasTarget::Any => String::new(),
        }
    }

    /// Reconstruct from the two storage columns. Errors on an unknown
    /// discriminant (DB corruption / schema drift).
    pub fn from_storage(kind: &str, value: &str) -> Result<Self, RoutingError> {
        match kind {
            "class" => capability_class_from_str(value)
                .map(AliasTarget::Class)
                .map_err(|_| {
                    RoutingError::InvalidEncoding("unknown capability_class discriminant")
                }),
            "model" => Ok(AliasTarget::Model(value.to_string())),
            // The value column is ignored for `any` (stored empty); tolerant
            // on read so a hand-edited value can't brick resolution.
            "any" => Ok(AliasTarget::Any),
            _ => Err(RoutingError::InvalidEncoding(
                "unknown target_kind discriminant",
            )),
        }
    }
}

/// An operator-editable named routing target — the ergonomic, drift-tolerant,
/// strategos-replaceable layer (decision 2). A client puts [`RouteAlias::name`]
/// in the `model` field; the operator re-labels models or redefines the alias
/// as the model landscape drifts, with no recipe/harness/schema touch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteAlias {
    /// Unique; what a client puts in the `model` field.
    pub name: String,
    /// The class floor or exact model this alias resolves to.
    pub target: AliasTarget,
    /// The policy preset for routing through this alias. `None` = the
    /// request/daemon default.
    pub policy: Option<PolicyPreset>,
    /// Whether routing through this alias may select hosted pools. Default
    /// `false`; an explicit operator opt-in when set (decision 1).
    pub allow_hosted: bool,
}

impl RouteAlias {
    /// Validate a route alias: a non-empty name and, for a `Model` target, a
    /// non-empty model id.
    pub fn validate(&self) -> Result<(), RoutingError> {
        if self.name.trim().is_empty() {
            return Err(RoutingError::InvalidAlias("name is empty"));
        }
        if let AliasTarget::Model(m) = &self.target
            && m.trim().is_empty()
        {
            return Err(RoutingError::InvalidAlias("model target is empty"));
        }
        Ok(())
    }
}

// =============================================================================
// Resolution (decision 2 — deterministic, total-ordered)
// =============================================================================

/// The outcome of resolving a request's target string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// The string matched a registered alias.
    Alias(RouteAlias),
    /// The string was not an alias but is an exact, known `model_variant_id`.
    ExactModel(String),
    /// The string is neither a registered alias nor a known model.
    NotFound,
}

/// Resolve a request's target string: **registered alias name ▸ exact known
/// `model_variant_id` ▸ `NotFound`**. An alias name shadows a colliding real
/// model id — the operator's explicit choice (the seeded `proxenos/` prefix
/// makes accidental collision unlikely; note OpenRouter ids are also
/// `vendor/model`-shaped). Pure over an injected `known_models` set so it is
/// fully unit-testable; the engine passes the routable-pool ids in 6.2.
pub fn resolve(
    aliases: &BTreeMap<String, RouteAlias>,
    target: &str,
    known_models: &BTreeSet<String>,
) -> Resolution {
    if let Some(alias) = aliases.get(target) {
        return Resolution::Alias(alias.clone());
    }
    if known_models.contains(target) {
        return Resolution::ExactModel(target.to_string());
    }
    Resolution::NotFound
}

// =============================================================================
// The request
// =============================================================================

/// The inference API flavor a request speaks — the client wire shape, fixed by
/// the endpoint surface the request arrived on (`/v1/messages` → `Anthropic`,
/// `/v1/chat/completions` → `OpenAiCompatible`). Drives the
/// [`FilterStage::Flavor`] hard-filter (v1.0/7.2): a request is routed only to
/// pools whose backend speaks its flavor.
///
/// Deliberately **exhaustive** (not `#[non_exhaustive]`): every flavor → behavior
/// mapping (the error-body shape, the inference path, the backend-kind filter) is
/// tightly coupled, so adding a flavor *should* be a compile error at each match
/// site rather than a silently-wrong wildcard. Cross-flavor translation is a v1.x
/// non-goal — the filter is the honest v1 answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiFlavor {
    /// The Anthropic Messages shape (`/v1/messages`).
    Anthropic,
    /// The OpenAI-compatible Chat Completions shape (`/v1/chat/completions`).
    OpenAiCompatible,
}

/// Whether a backend of `kind` can serve `flavor` — the [`FilterStage::Flavor`]
/// rule. oMLX, LM Studio, vLLM, and llama.cpp speak both shapes natively (vLLM
/// ships a native Anthropic `/v1/messages` on the default server since v0.11.1 —
/// superseding the older expectation that it would extend only the
/// OpenAI-compatible arm; llama.cpp's server serves `/v1/messages` too, verified
/// live on the b6xxx series — non-streaming, the full streaming SSE event set,
/// and `tool_use` blocks with `stop_reason: "tool_use"`). The hosted families
/// each speak their own. New backend kinds are admitted **conservatively**: a
/// kind not named here serves no flavor (it is filtered out until added
/// deliberately — e.g. a future Lemonade backend).
///
/// NOTE: the kind membership is a `matches!` allow-list, NOT a compile-checked
/// exhaustive match — adding a `BackendKind` variant does **not** error here, so
/// forgetting to admit a new dual-flavor local engine is a *silent* bug (it would
/// be unroutable). `flavor_admits_lm_studio_on_both_flavors`,
/// `flavor_admits_vllm_on_both_flavors`, and
/// `flavor_admits_llama_cpp_on_both_flavors` guard exactly this.
pub fn flavor_admits_kind(flavor: ApiFlavor, kind: BackendKind) -> bool {
    use BackendKind as K;
    match flavor {
        ApiFlavor::Anthropic => {
            matches!(
                kind,
                K::Mlx | K::LmStudio | K::Vllm | K::LlamaCpp | K::Anthropic
            )
        }
        ApiFlavor::OpenAiCompatible => {
            matches!(
                kind,
                K::Mlx | K::LmStudio | K::Vllm | K::LlamaCpp | K::OpenAiCompatible | K::OpenAi
            )
        }
    }
}

/// The longest [`RouteRequest::target`], in bytes. Whoever asks chooses that text, and
/// `route.decided` keeps it for good, so each door that routes refuses a longer one
/// before [`decide`](crate::decide). The number is the longest path on Linux: a server
/// may have a model's path as its id.
pub const TARGET_MAX_BYTES: usize = 4096;

/// What each door answers to a longer target. It does not repeat the name.
pub const TARGET_TOO_LONG: &str = "the model name is longer than 4096 bytes";

/// A routing request: a model string or alias, requirements, requestor
/// attribution, and the fail-closed hosted flag.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteRequest {
    /// The `model` field: an alias name or an exact `model_variant_id`. At most
    /// [`TARGET_MAX_BYTES`].
    pub target: String,
    /// Opt-in to hosted pools (decision 1). Default `false`; absent the flag
    /// (here or on the resolved alias), hosted pools are filter-excluded.
    pub allow_hosted: bool,
    /// Minimum context window the request needs, in tokens. `None` = unstated
    /// (a pool with unknown context passes); `Some` against unknown facts is a
    /// conservative miss (the engine, 6.2).
    pub min_context: Option<u32>,
    /// A required modality, if any. `None` = no modality constraint.
    pub required_modality: Option<Modality>,
    /// The API flavor (wire shape) this request speaks — fixes which backend
    /// kinds are eligible ([`FilterStage::Flavor`]). `None` = no flavor
    /// constraint (the operator dry-run path); the live endpoint always sets it.
    pub api_flavor: Option<ApiFlavor>,
    /// Override the daemon/alias default preset for this request (the
    /// operator's what-if knob over `route_dry_run`).
    pub policy_override: Option<PolicyPreset>,
    /// The requestor this request is attributed to (Principle 14; the typed
    /// enum as of byzantion/3.2 — local paths wrap `Requestor::Session`).
    pub requestor: Requestor,
    /// **Reserved, unscored in v1.** Amendment 01's prefill/decode ratio.
    /// Defined now so phase-7 can score it without a type change; the engine
    /// ignores it in v1 (phase-7 cannot infer it reliably yet).
    pub prefill_decode_ratio: Option<f32>,
    /// **Reserved, unscored in v1.** Amendment 01's latency requirement (a
    /// millisecond budget). Defined now, ignored by the v1 scorer.
    pub latency_budget_ms: Option<u32>,
    /// The request body size in bytes (byzantion/4.1). Only live dispatch
    /// sets it; scales the `network_distance` factor value for mesh-peer
    /// candidates (a big-prefill request tolerates distance a short
    /// interactive one doesn't — `future/0033` §3; the scaling is
    /// factor-value-side, the weight tables stay static). `None` = unstated
    /// (the dry-run path) — no shape scaling.
    pub request_bytes: Option<u64>,
}

// =============================================================================
// The decision and its explanation (engine output — assembled in 6.2)
// =============================================================================

/// How a request's target resolved — the discriminant recorded on the decision
/// and in `route.decided` (6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedKind {
    /// Resolved via a registered alias (carries the alias name).
    Alias(String),
    /// Resolved as an exact model (carries the `model_variant_id`).
    ExactModel(String),
}

impl ResolvedKind {
    /// The append-only discriminant string recorded in `route.decided` and on
    /// the wire (`"alias"` | `"model"`). Pairs with [`ResolvedKind::value`].
    /// The third `route.decided` resolution discriminant, `"unresolved"`, has
    /// no `ResolvedKind` (the engine returns before resolution); the codec adds
    /// it. The full set is `crate::codec::ROUTE_RESOLUTIONS`.
    pub fn kind_str(&self) -> &'static str {
        match self {
            ResolvedKind::Alias(_) => "alias",
            ResolvedKind::ExactModel(_) => "model",
        }
    }

    /// The resolved value — the alias name or the `model_variant_id`.
    pub fn value(&self) -> &str {
        match self {
            ResolvedKind::Alias(v) | ResolvedKind::ExactModel(v) => v,
        }
    }
}

/// The hard-filter stage that eliminated a near-miss candidate (the
/// [`NoEligiblePool`] report). The engine (6.2) populates these.
///
/// Near-miss attribution goes to the FIRST failing stage; the engine's order
/// is TargetMatch → Flavor → ContextWindow → Modality → PeerUnreachable →
/// CapabilityGate → HostedGate (rationale in [`crate::engine`]).
///
/// `#[non_exhaustive]`: the filter pipeline may grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilterStage {
    /// The pool did not match the resolved target (class floor or exact model).
    TargetMatch,
    /// The pool's backend does not speak the request's API flavor
    /// (`/v1/messages` Anthropic vs `/v1/chat/completions` OpenAI). v1.0/7.2.
    Flavor,
    /// The pool's context window did not satisfy the request's `min_context`.
    ContextWindow,
    /// The pool's model did not support the required modality.
    Modality,
    /// The pool is hosted and the request/alias did not set `allow_hosted`.
    HostedGate,
    /// The pool's origin peer is `Gone` / its view slice is stale
    /// (byzantion/4.1). Presence gates CANDIDACY with a named near-miss,
    /// never authorization — an absent peer's pools stay in the snapshot and
    /// explain themselves rather than silently vanishing.
    PeerUnreachable,
    /// The remote pool's model is outside the operator's configured fleet-use
    /// scope ([`crate::RegistrySnapshot::fleet_use_patterns`], byzantion/4.1).
    /// Never fires under the blanket default; it exists so scoped configs
    /// explain themselves (the hosted-gate near-miss parity).
    CapabilityGate,
}

/// Per-candidate score breakdown — every scoring factor's contribution. The
/// engine (6.2) fills these; the fields are the six factors decision 5 fixes
/// plus the `network_distance` factor byzantion/4.1 appended. Each is the
/// weighted contribution (preset weight × the factor's sub-score), so the
/// seven sum to [`RouteExplanation::total`]; see [`crate::scorer`] for the
/// sub-score definitions and the weight tables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteExplanation {
    /// Residency contribution (resident ▸ evictable ▸ paged_out ▸ not_served).
    pub residency: f64,
    /// Locality contribution — the SOVEREIGNTY factor as of byzantion/4.1
    /// (Local sovereignty preferred; a mesh peer's pools arrive
    /// sovereignty-`Local` and score as Local — your hardware, your trust
    /// domain). Keeps its name and per-sovereignty sub-score values; the
    /// network hop is [`RouteExplanation::network_distance`]'s job.
    pub locality: f64,
    /// Cost-vector contribution (probe-derived where it exists).
    pub cost: f64,
    /// Throughput contribution (`None` measured throughput = neutral).
    pub throughput: f64,
    /// Concurrency-headroom contribution (`concurrency_budget` − in-flight).
    pub headroom: f64,
    /// Capability contribution (class rank + a size bonus; the sixth factor,
    /// added in 6.2 to give `PreferLargestModel` a dimension to weight —
    /// scoring-only, it never overrides the unclassified-from-class-floor
    /// *filtering* contract).
    pub capability: f64,
    /// Network-distance contribution (byzantion/4.1, append-only growth —
    /// the locality split's second half): 1.0-valued for local candidates,
    /// pinned to the candidate's own locality sub-score for hosted ones (the
    /// neutrality pin), RTT-and-request-shape-derived for mesh peers. Any
    /// candidate set containing no mesh peer ranks byte-identically to the
    /// pre-fleet engine (the normative neutrality property).
    pub network_distance: f64,
    /// The weighted total (the value the chain is ordered by).
    pub total: f64,
}

/// Where a remote candidate lives: the attribution pair stamped onto a
/// [`RouteCandidate`] whose backend resolved in the snapshot's remote map
/// (byzantion/4.1). Rides the dry-run response and — for the selected
/// candidate — the `route.decided` payload, append-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteOrigin {
    /// The owning peer's device UUID — the canonical mesh identity.
    pub device_uuid: String,
    /// The owning peer's self-reported node name. Decorative (display-only —
    /// a `NodeId` is a hostname pin, NOT fleet-unique).
    pub node_name: String,
}

/// One ranked candidate in a [`RouteDecision`]'s fallback chain.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteCandidate {
    /// The selected pool.
    pub pool_id: PoolId,
    /// The candidate's weighted score (== `explanation.total`).
    pub score: f64,
    /// The per-factor breakdown.
    pub explanation: RouteExplanation,
    /// The owning peer, when the candidate's backend resolved in the
    /// snapshot's REMOTE map (byzantion/4.1) — structural origin, never a
    /// node-name comparison. `None` = a local candidate.
    pub origin: Option<RemoteOrigin>,
}

/// A successful routing decision: the resolved target, the chosen preset, and
/// the ranked candidate chain (the explicit fallback list). The engine (6.2)
/// assembles it.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteDecision {
    /// How the target resolved.
    pub resolution: ResolvedKind,
    /// The preset that scored the chain.
    pub preset: PolicyPreset,
    /// The ranked candidates, best first.
    pub chain: Vec<RouteCandidate>,
}

/// A candidate that almost matched, and which hard filter eliminated it — the
/// near-miss report carried by [`NoEligiblePool`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearMiss {
    /// The pool that was filtered out.
    pub pool_id: PoolId,
    /// Which hard filter eliminated it.
    pub eliminated_by: FilterStage,
}

/// The no-eligible-pool outcome: nothing survived the hard filters. Carries the
/// near-miss explanations (which filter eliminated each almost-candidate;
/// hosted near-misses name the [`FilterStage::HostedGate`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoEligiblePool {
    /// How the target resolved (so the report can name what was asked for).
    pub resolution: ResolvedKind,
    /// The preset that was in force (request override ▸ alias policy ▸ daemon
    /// default). The target resolved and a preset was chosen even though no
    /// pool survived the filters, so `route.decided` records which policy was
    /// applied — the operator's what-if over a saturated/empty landscape still
    /// answers "under which preset?". (A [`RouteDecision`] carries its own
    /// `preset`; the [`crate::RouteOutcome::Unresolved`] arm has none — it
    /// returns before preset resolution.)
    pub preset: PolicyPreset,
    /// The almost-candidates and why each was eliminated.
    pub near_misses: Vec<NearMiss>,
}
