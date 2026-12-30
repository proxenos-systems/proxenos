// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Command DTOs — the single source of truth for the frontend's
//! TypeScript types.
//!
//! Every type a Tauri command sends across the webview boundary lives
//! here with a `#[derive(TS)]`; `cargo test -p proxenos-app --lib`
//! regenerates `app/src/lib/bindings/*.ts` (the `export_bindings_*`
//! tests ts-rs derives), and CI fails on a dirty diff — the drift
//! check. This module is deliberately cross-platform: the codegen
//! check runs on plain Linux CI with none of the macOS half's deps.

use serde::Serialize;
use ts_rs::TS;

/// The daemon-connection pane's whole state: one snapshot answering
/// "am I connected, as whom, over what". All `Option` fields are
/// `None` while disconnected.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct DaemonStatus {
    /// Whether an IPC session to `proxd` is currently open.
    pub connected: bool,
    /// The daemon's self-reported version (from `Ping`).
    pub daemon_version: Option<String>,
    /// The open session's id, as the daemon allocated it.
    pub session_id: Option<String>,
    /// The identity the session authenticated as.
    pub user_handle: Option<String>,
    /// Session-bound capabilities instantiated at open (the owner
    /// template count — 7 for a fresh owner session).
    pub capabilities_issued: Option<u32>,
    /// The daemon socket the session is connected over.
    pub socket_path: Option<String>,
}

impl DaemonStatus {
    /// The disconnected snapshot.
    pub fn disconnected() -> Self {
        Self {
            connected: false,
            daemon_version: None,
            session_id: None,
            user_handle: None,
            capabilities_issued: None,
            socket_path: None,
        }
    }
}

/// One session-visible capability, as the daemon's `ListCapabilities`
/// reports it (the compact `CapabilitySummary` view — the structured
/// grant stays daemon-side; the pane shows what the session *holds*,
/// it never interprets authority).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct SessionCapability {
    /// Capability id (UUID).
    pub id: String,
    /// Append-only grant-kind discriminant (e.g. `"sandbox_lifecycle"`).
    pub grant_kind: String,
    /// `"session"` | `"task"` | `"user"`.
    pub binding: String,
    /// Operator-facing label from the issuing template (may be empty).
    pub label: String,
    /// RFC 3339 issue timestamp.
    pub issued_at: String,
    /// RFC 3339 expiry; empty when none.
    pub expires_at: String,
    /// Whether the capability has been revoked.
    pub revoked: bool,
}

/// One registered backend instance, projected for the pools pane
/// (v1.0/8.4). Enum-valued facts carry the canonical append-only
/// discriminant strings (`proxenos_pools::types::*_str`); presentation
/// labels are the frontend's concern.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct BackendView {
    /// Backend instance id (UUID).
    pub id: String,
    /// Engine / provider discriminant (e.g. `"mlx"`, `"anthropic"`).
    pub kind: String,
    /// Paging-policy discriminant (e.g. `"demand_paged"`, `"hosted"`).
    pub paging_policy: String,
    /// Node-local endpoint URL.
    pub endpoint_url: String,
    /// Advisory reachability discriminant (`"reachable"` /
    /// `"unreachable"`), written by the probe.
    pub reachability: String,
    /// Backend-reported version; `None` until a reachable probe.
    pub backend_version: Option<String>,
    /// RFC 3339 timestamp of the last probe; `None` = never probed.
    pub last_probed_at: Option<String>,
    /// Reconcile-time `model_variant_id` prefix filters.
    pub model_filter: Vec<String>,
    /// Memory admission ceiling in bytes (probe-observed for oMLX,
    /// else operator-set); `None` = unknown/unbounded. The memory
    /// view's frame. Well under 2^53, so `number` is exact.
    #[ts(type = "number | null")]
    pub memory_ceiling_bytes: Option<u64>,
}

/// A measured throughput sample (see `ThroughputSample`).
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct ThroughputView {
    /// Tokens per second measured.
    pub tok_per_s: f32,
    /// Concurrency at measurement (`1` = idle calibration).
    pub measured_at_concurrency: u32,
}

/// A pool's nonzero cost vector; omitted entirely when both prices are
/// zero (local pools are ≈ free — showing `$0` would imply a measured
/// price).
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CostView {
    /// Input price in USD per million tokens.
    pub input_usd_per_mtok: f64,
    /// Output price in USD per million tokens.
    pub output_usd_per_mtok: f64,
}

/// One pool, projected for the pools pane (v1.0/8.4). The class is the
/// *effective* class (override ▸ facts-thresholds ▸ unclassified, the
/// 6.1 derivation) — `None` means unclassified, which the routing
/// engine treats conservatively.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct PoolView {
    /// Pool id (UUID).
    pub id: String,
    /// The backend instance serving this pool (join key into the
    /// backends list).
    pub backend_instance: String,
    /// Backend-reported model identity.
    pub model_variant_id: String,
    /// Serving-config discriminator; `None` for the plain pool.
    pub serving_variant: Option<String>,
    /// Effective capability class discriminant (`"small"` …
    /// `"frontier"`); `None` = unclassified.
    pub class: Option<String>,
    /// Whether `class` comes from an operator override (vs derived
    /// from model facts).
    pub class_overridden: bool,
    /// Advisory residency discriminant (e.g. `"resident"`).
    pub residency: String,
    /// Last calibrated throughput; `None` = never calibrated.
    pub effective_throughput: Option<ThroughputView>,
    /// Operator enable/disable (the third orthogonal axis).
    pub enabled: bool,
    /// RFC 3339 timestamp of the last probe; `None` = never probed.
    pub last_probed_at: Option<String>,
    /// Context window in tokens; `None` = unknown.
    pub context_window: Option<u32>,
    /// Cost per million tokens; `None` when ≈ free (local).
    pub cost: Option<CostView>,
    /// On-device weight size in bytes (measured, else the backend's
    /// estimate); `None` = unknown. The memory view's box sizes.
    #[ts(type = "number | null")]
    pub size_bytes: Option<u64>,
}

/// A decoded async-job result, by job kind (the 8.2 discriminants;
/// one decode per kind, mirroring the sync response codec — "one
/// codec, both doors").
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub enum JobResultView {
    /// `calibrate_pool`'s sample (throughput's only writer).
    PoolCalibrate {
        tok_per_s: f32,
        measured_at_concurrency: u32,
    },
    /// `recipe_launch`'s provisioned sandbox (consumed by the 8.5
    /// recipes pane; decoded here so the job surface is complete).
    RecipeLaunch {
        sandbox_id: String,
        /// How the install command for the agent instructions ended; `None` = the recipe
        /// has none or has them switched off, or the daemon is older than they are.
        agent_instructions_report: Option<AgentInstructionsReportView>,
    },
}

/// How a launch's install command for the agent instructions ended (`future/0214`).
/// Only the launch's own answer has the output: the audit log never holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AgentInstructionsReportView {
    /// `"ran"` | `"failed"` | `"wall_clock"` (append-only).
    pub result: String,
    pub exit_code: Option<i32>,
    /// The daemon's own words where an exit code says nothing; else empty.
    pub detail: String,
    /// The end of what the command printed, as plain text. The sandbox chose
    /// these characters: show them as text, never as markup or links.
    pub stdout: String,
    /// As `stdout`.
    pub stderr: String,
}

/// One async job as the app tracks it (v1.0/8.2 registry semantics:
/// session-scoped, in-memory, dropped at session close). Also the
/// payload of the `job-changed` Tauri event.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct JobView {
    /// Job id (UUID).
    pub id: String,
    /// `"recipe_launch"` | `"pool_calibrate"` (append-only).
    pub kind: String,
    /// `"running"` | `"completed"` | `"failed"` (append-only).
    pub state: String,
    /// RFC 3339 submission timestamp.
    pub submitted_at: String,
    /// RFC 3339 completion timestamp; `None` while running.
    pub finished_at: Option<String>,
    /// Wire error code (one of the eight); `None` unless failed.
    pub error_code: Option<String>,
    /// Human-readable failure detail; `None` unless failed.
    pub error_message: Option<String>,
    /// Decoded result; `None` unless completed.
    pub result: Option<JobResultView>,
}

/// One `route.decided` audit entry, projected for the status pane's
/// feed (the audit-browser down-payment). Field semantics follow the
/// append-only `RouteDecidedPayload`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RouteDecision {
    /// Audit-chain sequence (the feed's poll cursor). Monotonic and
    /// session-lifetime-small; `number` is safe far beyond any local
    /// log size.
    #[ts(type = "number")]
    pub sequence: u64,
    /// RFC 3339 entry timestamp.
    pub timestamp: String,
    /// The request's target string (alias or model id).
    pub target: String,
    /// `"alias"` | `"model"` | `"unresolved"`.
    pub resolution: String,
    /// `"decided"` | `"no_eligible"` | `"unresolved"`; `"—"` when the payload
    /// was left out.
    pub outcome: String,
    /// The selected pool; `None` unless decided.
    pub selected_pool_id: Option<String>,
    /// The preset that scored (or would have); `None` when unresolved.
    pub preset: Option<String>,
    /// Chain length (decided) / near-miss count (no_eligible) / 0.
    pub candidate_count: u32,
    /// Structural attribution: `"host-loopback"` / `"sandbox:<id>"`;
    /// `None` for a dry-run; `"—"` when the payload was left out.
    pub requestor_context: Option<String>,
}

/// One route alias — the operator-editable named-target table row
/// (v1.0/phase-6). Both a command result AND a command input (the
/// editor round-trips it), hence `Deserialize`.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RouteAlias {
    /// The operator-facing key (e.g. `proxenos/small`).
    pub name: String,
    /// `"class"` | `"model"`.
    pub target_kind: String,
    /// A class discriminant (`"small"` … `"frontier"`) or a
    /// `model_variant_id`, per `target_kind`. The seeded
    /// `proxenos/default` uses the `"any"` policy target.
    pub target_value: String,
    /// Per-alias preset discriminant; `None` = the daemon default
    /// applies.
    pub policy: Option<String>,
    /// Per-alias hosted opt-in (OR'd with the request's).
    pub allow_hosted: bool,
}

/// The score breakdown for one dry-run candidate (each a weighted
/// contribution; `total` is their sum — the ranking key). Seven factors as
/// of byzantion/4.1: `locality` is the sovereignty contribution and
/// `network_distance` the appended split half.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RouteFactors {
    pub residency: f64,
    pub locality: f64,
    pub cost: f64,
    pub throughput: f64,
    pub headroom: f64,
    pub capability: f64,
    pub network_distance: f64,
    pub total: f64,
}

/// One ranked dry-run candidate.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RouteCandidateView {
    /// Pool id (join key into the pools list for display names).
    pub pool_id: String,
    /// Total score (the chain is ordered by it, best first).
    pub score: f64,
    /// The factor breakdown; absent only if the daemon omitted it.
    pub factors: Option<RouteFactors>,
}

/// One near-miss: a candidate a hard filter eliminated before scoring.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct NearMissView {
    /// Pool id (join key).
    pub pool_id: String,
    /// Filter-stage discriminant (`"target_match"`, `"context_window"`,
    /// `"modality"`, `"hosted_gate"`, `"flavor"`, `"peer_unreachable"`,
    /// `"capability_gate"`).
    pub eliminated_by: String,
}

/// A dry-run outcome — the explain view's whole payload, mirroring the
/// engine's `RouteOutcome` 1:1.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub enum DryRunOutcome {
    /// A ranked chain exists.
    Decided {
        /// `"alias"` | `"model"` — how the target resolved.
        resolution_kind: String,
        /// The resolved alias name or model id.
        resolution_value: String,
        /// The preset that scored (always concrete).
        preset: String,
        /// Best first, with per-candidate factor breakdowns.
        chain: Vec<RouteCandidateView>,
    },
    /// The target resolved but every candidate was hard-filtered out.
    NoEligible {
        resolution_kind: String,
        resolution_value: String,
        /// The preset that WOULD have scored.
        preset: String,
        near_misses: Vec<NearMissView>,
    },
    /// The target is neither an alias nor a known model id.
    Unresolved { target: String },
}

/// One enrolled credential's metadata, projected for the credentials
/// pane (v1.0/8.5). Structurally secret-free: the wire view
/// (`CredentialMetadata`) never carries the bytes — those live in the
/// OS keychain and only ever reach an operation at use time.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CredentialView {
    /// Credential id (UUID).
    pub id: String,
    /// Provider tag (e.g. `"anthropic"`, `"github"`); operator-chosen.
    pub provider: String,
    /// `"api_key"` | `"oauth_token"` | `"ssh_private_key"` |
    /// `"username_password"` | `"generic"`.
    pub kind: String,
    /// Operator-facing label (unique per provider).
    pub label: String,
    /// Free-form scope strings.
    pub scopes: Vec<String>,
    /// RFC 3339 enrollment timestamp.
    pub created_at: String,
    /// RFC 3339 timestamp of the last handle use; `None` = never used.
    pub last_used_at: Option<String>,
    /// RFC 3339 expiry; `None` = no expiry.
    pub expires_at: Option<String>,
    /// Whether the credential has been revoked.
    pub revoked: bool,
}

/// One credential-usage audit event, projected for the credentials
/// pane's per-credential history (v1.0/8.5) — a read-only join over
/// the four existing kinds (`handle.issued` / `handle.used` /
/// `handle.use_denied` / `credential.resolved`); denials carry no
/// credential id on the wire and are attributed through the issued
/// events' handle→credential map.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CredentialUsageEvent {
    /// Audit-chain sequence (stable sort key). Local log sizes sit far
    /// under 2^53, so `number` is exact.
    #[ts(type = "number")]
    pub sequence: u64,
    /// RFC 3339 entry timestamp.
    pub timestamp: String,
    /// The credential the event concerns (the pane's group key).
    pub credential_id: String,
    /// `"handle.issued"` | `"handle.used"` | `"handle.use_denied"` |
    /// `"credential.resolved"` (append-only audit kinds, verbatim).
    pub event_kind: String,
    /// What the event authorized or performed: the operation (used),
    /// the allowed operations joined `", "` (issued), or the
    /// daemon-side consumer discriminant (resolved). `None` for
    /// denials.
    pub operation: Option<String>,
    /// Sandbox attribution when the use came through
    /// `use_handle_from_sandbox`; `None` for direct session use.
    pub calling_sandbox: Option<String>,
    /// Denial reason discriminant (`handle.use_denied` only).
    pub reason: Option<String>,
}

/// One mount-structure entry of a recipe: guest-side shape only — the
/// host path arrives at launch time, never stored.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeMountView {
    /// `"workspace"` | `"harness"` (the canonical `mount_role_str` set).
    pub role: String,
    /// Absolute path inside the sandbox.
    pub guest_path: String,
    /// `true` mounts read-write; `false` read-only.
    pub read_write: bool,
}

/// One egress allow-list entry. `pattern` is the PRD textual form
/// (`api.github.com` exact; `*.github.com` subdomain glob — never the
/// apex). Ports/protocols ride along for round-trip fidelity; the
/// editor adds plain HTTPS rows and carries existing rows verbatim.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AllowedDestinationView {
    /// Textual host pattern (`DnsHostPattern::parse`'s input form).
    pub pattern: String,
    /// Explicit ports; empty = the protocol's scheme default (443/…).
    pub ports: Vec<u32>,
    /// `"https"` | `"http"` | `"ssh"` | `"tcp"` — pane-local labels for
    /// the wire enum (no canonical string set exists for it; v1.0
    /// egress enforces HTTPS-CONNECT regardless).
    pub protocols: Vec<String>,
    /// The private-address opt-in (future/0158): `true` lets the egress
    /// proxy dial a PRIVATE address this row's name resolves to. Absent =
    /// false: the editor's Private address box writes `true` or removes the
    /// field, so a row turned on and off again saves as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub allow_private_addresses: Option<bool>,
}

/// One named egress group (release-readiness F3): a curated, measured set of
/// HTTPS:443 hosts the recipes editor can add to an allow-list in one step.
/// Vocabulary only — a recipe stores plain destinations, never a group.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EgressGroupView {
    /// The closed group id (`EgressGroup::as_str`), e.g. `"python"`.
    pub id: String,
    /// The name a developer recognizes, with the tools it serves.
    pub label: String,
    /// What the hosts are for and what reaching them exposes.
    pub why: String,
    /// The group's own hosts, exact.
    pub hosts: Vec<String>,
    /// Ids of the groups adding this one also adds.
    pub requires: Vec<String>,
}

/// The editor's read of a draft's rows: after a group click, the new rows;
/// after a hand edit, the rows as sent. With the presence they read as, and
/// per row the wildcard warning.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EgressGroupToggleView {
    pub destinations: Vec<AllowedDestinationView>,
    pub presence: Vec<EgressGroupPresenceView>,
    /// One entry per row of `destinations`, in order:
    /// `proxenos_capabilities::wildcard_note` for a `*.` row under the
    /// draft's real `allow_http` (the text proxd's startup WARN logs for the
    /// stored row), else `null` (an exact row, or one that does not parse).
    pub wildcard_notes: Vec<Option<String>>,
    /// One entry per row of `destinations`, in order: which catalog groups
    /// list this row's EXACT host (PRD ux.md D6, 0236), read from the same
    /// rows as `wildcard_notes` so the tags, the summary and the notes are
    /// always one draft.
    pub row_membership: Vec<RowMembershipView>,
    /// One entry per row of `destinations`, in order: whether the editor
    /// offers the private-address opt-in there. `false` on a `.mesh` row,
    /// whose name is never resolved.
    pub private_opt_in_applies: Vec<bool>,
}

/// One row's catalog membership (D6): exact host-name membership in the
/// app's egress-group catalog (`EgressGroupView.hosts`), not reachability
/// (that is `EgressGroupPresenceView`) and not approval of the row's ports
/// or protocols. A `*.` row is never a member, even when it fills a bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RowMembershipView {
    /// The exact host is in these groups' host lists (group ids).
    Member { groups: Vec<String> },
    /// A valid row whose host no group lists (every wildcard row).
    Outside,
    /// The row does not parse (empty, half-typed, a bad port): "check host",
    /// counted apart from the outside rows.
    Invalid,
}

/// How much of one egress group an allow-list reaches, under the picker's ONE
/// reading: the allow-list's rows with `allow_http` off. `included` counts the
/// group's own hosts the egress proxy would admit on port 443 under any
/// declared protocol except plain HTTP (a host only an `http` row reaches is
/// missing, so the group survives `allow_http` being turned off); `total` is
/// the group's own host count. `full` is what a click decides on: every own
/// host counted AND every group this one requires full too. `http_only` is
/// the display's second reading, under the draft's REAL `allow_http`: own hosts
/// the proxy would still admit, but only through an `http` row on 443 — never
/// in `included`, shown so a group the picker reads as missing a host is not
/// mistaken for unreachable.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EgressGroupPresenceView {
    /// The group id.
    pub id: String,
    /// The group's own hosts admitted on 443 (plain HTTP not counted).
    pub included: u32,
    /// The group's own host count.
    pub total: u32,
    /// `included == total` for this group and every group it requires.
    pub full: bool,
    /// Own hosts the proxy admits only through an `http` row on 443 under the
    /// draft's real `allow_http` (0 while it is off).
    pub http_only: u32,
    /// The proxy admits at least one of the group's own hosts on 443 under
    /// the real `allow_http` (`included + http_only > 0`): the recipes table
    /// shows a chip for exactly these groups, so it never hides one a launch
    /// can reach.
    pub reached: bool,
}

/// One credential the launch issues a fresh handle for (the recipe
/// names the credential, never bytes; v1.0/5.4).
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CredentialHandleRefView {
    /// The credential's UUID (join key into the credentials pane).
    pub credential_id: String,
    /// `operation_str` discriminant (e.g. `"env_inject:ANTHROPIC_API_KEY"`).
    pub operation: String,
    /// The env var the resolved secret is injected as.
    pub env_name: String,
}

/// One literal env entry (endpoint vars win on name collision).
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EnvVarView {
    pub name: String,
    pub value: String,
}

/// A recipe's resource caps. WASM-only fields (fuel, epoch) are not
/// carried: v1.0 recipes are native and the editor would only ever
/// write `None` for them.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeLimitsView {
    /// Hard memory cap in bytes (well under 2^53).
    #[ts(type = "number")]
    pub memory_bytes: u64,
    /// Millicores; 1000 = one full core.
    pub cpu_millicores: u32,
    /// Max pids; `None` inherits the parent cgroup's value.
    pub pids_max: Option<u32>,
    /// Wall-clock kill time in milliseconds.
    #[ts(type = "number")]
    pub wall_time_ms: u64,
}

/// A recipe's endpoint env-injection config.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EndpointConfigView {
    /// `http(s)://…` host root (never `/v1`-suffixed) or the
    /// `proxenos://broker` sentinel (phase-7).
    pub base_url: String,
    /// `"anthropic"` | `"openai_compatible"` (canonical
    /// `api_flavor_str` set).
    pub api_flavor: String,
    /// Model the harness should request; `None` = its default.
    pub model_override: Option<String>,
}

/// `RecipeView::agent_approval`'s value when an older frontend omits it: the
/// bottom rung, `AgentApproval::Deny.as_str()`. A literal because this module
/// stays free of the desktop-only crates (the codegen check runs without
/// them); `recipes.rs` maps both ways through the one `as_str` mapping.
fn default_agent_approval() -> String {
    "deny".to_owned()
}

/// A recipe's agent instructions (`future/0214`): the command that installs
/// them, and their text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AgentInstructionsView {
    /// Run in the sandbox at every launch, after the setup command.
    pub command: String,
    /// `None` = the default text of the proxd that launches; `""` = no text;
    /// anything else is the user's own.
    #[ts(type = "string | null")]
    pub text: Option<String>,
    /// Switched off: a launch does not run the command, and the recipe keeps it.
    pub off: bool,
}

/// What the daemon ships for the agent instructions: the editor shows the text
/// that a launch will use, and not one of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AgentInstructionsDefaultsView {
    pub text: String,
    pub presets: Vec<AgentInstructionsPresetView>,
}

/// An install command that the daemon ships, word for word as a recipe stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AgentInstructionsPresetView {
    /// The agent's name, for a person to read.
    pub agent: String,
    pub command: String,
}

/// The answer to `recipes_list`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeListView {
    pub recipes: Vec<RecipeView>,
    /// `None` = a daemon from before the agent instructions.
    pub agent_instructions_defaults: Option<AgentInstructionsDefaultsView>,
}

/// One harness recipe, projected for the recipes pane (v1.0/8.5) —
/// the FULL descriptor, both a command result and a command input
/// (the editor round-trips it through the canonical domain
/// conversions, which validate before any mutation).
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeView {
    /// Recipe id (UUID). Empty for a not-yet-registered recipe; the
    /// daemon assigns ids server-side at register, and an edit keeps it
    /// (release-readiness T13).
    pub id: String,
    /// The content hash of the descriptor this view was projected from
    /// (release-readiness T13): the compare-and-swap token a save sends with
    /// the in-place update, so a save from a stale load is refused. Empty
    /// for a not-yet-registered recipe.
    #[serde(default)]
    pub content_hash: String,
    /// Operator-facing name; unique among enabled recipes.
    pub name: String,
    /// The recipe's own version string.
    pub recipe_version: String,
    /// One-shot provisioning argv; `None` = no setup step.
    pub setup_command: Option<Vec<String>>,
    /// The harness invocation argv (e.g. `["claude"]`).
    pub entrypoint: Vec<String>,
    /// `"native_vm"` | `"wasm"` (pane-local projection of the request enum), or
    /// a placeholder for a stored kind that does not exist. `"native_vm"` is the
    /// virtualized floor (byzantion/8.3), which every new recipe asks for.
    pub kind_requested: String,
    pub limits: RecipeLimitsView,
    pub mount_spec: Vec<RecipeMountView>,
    /// The egress allow-list (the policy's operator-meaningful axis;
    /// the single source for launches and tag-60).
    pub allowed_destinations: Vec<AllowedDestinationView>,
    /// Plain-HTTP opt-in (lattice/forward-compat; inert in v1.0).
    pub allow_http: bool,
    /// Per-connection bandwidth cap (lattice/forward-compat; inert in
    /// v1.0). Carried for round-trip fidelity, not edited.
    #[ts(type = "number | null")]
    pub bandwidth_cap_bps: Option<u64>,
    /// Explicit SSH-agent brokering opt-in; every Unix tier since gortyn/3.3.
    #[serde(default)]
    pub agent_brokering: bool,
    /// gortyn/4.3: the key-holding seat the recipe's agent door forwards to.
    /// Edited in the pane (P4-47); `None` = this seat's own agent.
    #[serde(default)]
    #[ts(type = "string | null")]
    pub agent_forward_target: Option<String>,
    /// gortyn/phase-6: the approval rung the recipe's agent capability is
    /// issued with — `"deny"` (the default) | `"prompt"` (the canonical
    /// `AgentApproval::as_str` set). The editor's Signing approval control
    /// (Refuse / Ask at this seat, PRD ux.md W-A); a value it does not know
    /// rides verbatim, never narrowed.
    #[serde(default = "default_agent_approval")]
    pub agent_approval: String,
    /// The agent instructions; `None` = the recipe has none. Carried through a
    /// save unchanged: the editor has no control for them yet.
    #[serde(default)]
    pub agent_instructions: Option<AgentInstructionsView>,
    pub credential_handles: Vec<CredentialHandleRefView>,
    pub endpoint_config: EndpointConfigView,
    /// `"session"` | `"one_shot"` (canonical `lifetime_str` set).
    pub lifetime: String,
    pub extra_env: Vec<EnvVarView>,
    /// The operator kill-switch; a disabled recipe is not launchable
    /// and its name is reusable.
    pub enabled: bool,
    /// How much of each egress group the allow-list reaches, computed by the
    /// app core when it projects the recipe (release-readiness F3). Output
    /// only: a save ignores it.
    #[serde(default)]
    pub egress_presence: Vec<EgressGroupPresenceView>,
}

/// Whether the app may write a recipe descriptor now (PRD ux.md 0142
/// option C): exact app/daemon version equality on the CURRENT session. Both
/// write doors re-check it under the session lock; this read only lets the
/// editor say so before the operator presses Save.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeWriteCheck {
    /// This app bundle's version.
    pub app_version: String,
    /// The connected daemon's reported version; `None` when it reported an
    /// empty one.
    pub daemon_version: Option<String>,
    /// `true` only for an equal, non-empty pair on the session asked about.
    pub allowed: bool,
    /// The plain line naming what to do; `None` when allowed.
    pub line: Option<String>,
}

/// The launch dialog's plan for one recipe (PRD ux.md D6, 0141 A+), decided
/// in the app core: how each declared role is realized on this host, where
/// proxd's managed harness folder is, and the remembered workspace. A read:
/// nothing is created until the launch itself.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct LaunchPlanView {
    /// One entry per declared role, in declaration order, first mount wins.
    pub roles: Vec<LaunchRoleView>,
    /// proxd's managed harness folder for this recipe,
    /// `<collection>/<recipe id>/harness`, as a display path; `None` when the
    /// recipe has no binding harness role or this account has no home.
    /// proxd creates and checks it at launch (release-readiness T13).
    pub harness_home: Option<String>,
    /// That folder when it already exists on disk (the remove sheet's "kept"
    /// path); `None` when there is none.
    pub kept_home: Option<String>,
    /// The workspace folder remembered for this recipe (by its id), only
    /// while it is still a folder on this seat.
    pub remembered_workspace: Option<String>,
    /// A workspace was remembered but is no longer a folder: re-select.
    pub remembered_missing: bool,
    /// A workspace was remembered, but its path is a link or goes through one,
    /// which proxd does not share: re-select.
    pub remembered_link: bool,
}

/// One declared role in a [`LaunchPlanView`].
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct LaunchRoleView {
    /// `"workspace"` | `"harness"` (canonical `mount_role_str`).
    pub role: String,
    pub guest_path: String,
    pub read_write: bool,
    /// This build can name the role. An unknown one (a newer descriptor)
    /// is still planned, realized like a workspace, but never picked or
    /// supplied: the dialog refuses it where it binds and names it where it
    /// is scratch.
    pub known: bool,
    /// The operator picks this role's folder (the workspace).
    pub pickable: bool,
    /// A launch without a folder for this role is refused (binding paths).
    pub required: bool,
    /// proxd supplies its managed folder (a binding harness role).
    pub managed: bool,
    /// Guest scratch: the workspace on the virtualized Linux/Windows floor
    /// when none is chosen (the harness there only for a launch without
    /// the writable-binds permission, which the app never makes).
    pub temporary: bool,
    /// The recipe's harness image (release-readiness harness image): the
    /// harness home on the virtualized Linux and Windows tiers, kept between
    /// launches in one file proxd manages; no host folder is taken.
    pub image: bool,
}

/// The app-local preferences (PRD ux.md §Data inventory): labels, the
/// words/UUID toggle, remembered workspaces. `unreadable` names a file the
/// app could not read; the maps are then empty and writes are refused until
/// the operator chooses Start fresh.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AppPrefsView {
    pub labels: std::collections::BTreeMap<String, String>,
    pub show_uuids: bool,
    pub workspaces: std::collections::BTreeMap<String, String>,
    pub unreadable: Option<String>,
}

/// One sandbox, projected for the recipes pane's status section.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct SandboxView {
    /// Sandbox id (UUID).
    pub id: String,
    /// `kind_str` discriminant (`"native_linux_vm"` | `"native_macos_vm"`
    /// | `"native_windows_vm"` | `"wasm_instance"`).
    pub kind: String,
    /// Backend-assigned name (the exec/attach scope key).
    pub name: String,
    /// Owning task; `None` = session-bound.
    pub owning_task: Option<String>,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// RFC 3339 termination timestamp; `None` while live.
    pub terminated_at: Option<String>,
    /// Observation-based termination reason; `None` while live.
    pub termination_reason: Option<String>,
    /// Memory cap in bytes (well under 2^53).
    #[ts(type = "number")]
    pub memory_bytes: u64,
    /// Effective cpu allocation in millicores.
    pub cpu_millicores: u32,
}

/// One `recipe.launched` audit entry — the sandbox→recipe correlation
/// the status section joins on (the payload links recipe id → name →
/// sandbox id; emitted only on a fully-provisioned launch).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RecipeLaunchEvent {
    /// Audit-chain sequence (stable sort key; far under 2^53).
    #[ts(type = "number")]
    pub sequence: u64,
    /// RFC 3339 entry timestamp.
    pub timestamp: String,
    pub recipe_id: String,
    pub recipe_name: String,
    pub sandbox_id: String,
    /// `AgentInstructionsReportView::result`; `None` = the recipe had no agent
    /// instructions or had them switched off, or an entry from before them.
    pub agent_instructions_result: Option<String>,
    pub agent_instructions_exit_code: Option<i32>,
}

/// One launch-time `(role, host path)` mount argument (the recipe
/// stores structure; host paths are launch arguments, never
/// persisted).
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct LaunchMountArg {
    /// `"workspace"` | `"harness"`.
    pub role: String,
    /// Absolute host path to bind.
    pub host_path: String,
}

/// A recipe launch that would take this user's running sandboxes over
/// the host's memory budget: host total less the editor's reserve,
/// counted once. The launch dialog warns with these numbers and offers
/// "Launch anyway"; it never refuses. All byte counts are well under
/// 2^53.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MemoryOvercommit {
    /// The host's memory.
    #[ts(type = "number")]
    pub host_bytes: u64,
    /// What the budget leaves for the host itself.
    #[ts(type = "number")]
    pub reserve_bytes: u64,
    /// `host_bytes - reserve_bytes`.
    #[ts(type = "number")]
    pub budget_bytes: u64,
    /// The running sandboxes' memory caps, summed.
    #[ts(type = "number")]
    pub running_bytes: u64,
    /// How many running sandboxes `running_bytes` sums.
    pub running_count: u32,
    /// The launching recipe's memory cap.
    #[ts(type = "number")]
    pub new_bytes: u64,
    /// `running_bytes + new_bytes`, which is over `budget_bytes`.
    #[ts(type = "number")]
    pub total_bytes: u64,
}

/// The `attach-exit` Tauri event payload: a terminal session ended
/// (the guest process exited, or the attach connection died). Codes
/// follow the wire `AttachExit` semantics: `signal != 0` means
/// killed-by-signal with `exit_code = -1`; both `None` means the
/// connection dropped without a final frame.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AttachExitEvent {
    /// The app-side attach session id.
    pub attach_id: String,
    /// Process exit code; `None` when the connection died first.
    pub exit_code: Option<i32>,
    /// Killing signal number; `None`/0-suppressed.
    pub signal: Option<i32>,
}

/// The result of onboarding's pre-registration local-engine probe
/// (v1.0/8.6; generalized to any local engine at v1.0/phase-9): "is an
/// OpenAI-compatible engine serving at this endpoint?" A normal answer
/// either way — `serving: false` with `error: None` is the ordinary
/// nothing-there-yet case, not a failure.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct LocalEngineProbe {
    /// Whether the endpoint answered `/v1/models` with a model list.
    pub serving: bool,
    /// The endpoint probed (normalized: trimmed, no trailing slash) —
    /// echoed so the UI shows exactly what was checked.
    pub endpoint: String,
    /// How many models the engine listed (the full count, even when
    /// `models` is sampled).
    pub model_count: u32,
    /// A sample of served model ids (capped — enough to show it's real).
    pub models: Vec<String>,
    /// A human-readable reason when `serving` is false for a noteworthy
    /// reason (wrong shape on the port, an HTTP error). `None` for the
    /// ordinary unreachable/timeout case.
    pub error: Option<String>,
}

/// Launch-at-login state for the Settings toggle (v1.0/8.6) — the
/// macOS LaunchAgent and the Linux systemd user service report through
/// the same shape. `available` is false when the app isn't running from
/// a `.app` bundle / has no resolvable `proxd` (a dev `cargo run`), so
/// the toggle disables itself rather than register a dev binary.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct LaunchAgentStatus {
    /// Whether launch-at-login can be managed here (running from a
    /// bundle with a sibling `proxd`).
    pub available: bool,
    /// Whether the daemon is registered to start at login (the toggle is
    /// on): on macOS the LaunchAgent plist is installed; on Linux systemd
    /// reports the user unit ENABLED — not merely that the unit file
    /// exists, which a hand `systemctl --user disable` leaves behind.
    pub registered: bool,
    /// Whether the service manager currently reports the daemon
    /// loaded/running (launchd `print`; systemd `is-active`).
    pub running: bool,
    /// The resolved bundled `proxd` path; `None` when not bundled.
    pub proxd_path: Option<String>,
    /// What the switch and the state word cannot say. On Linux: that turning
    /// the toggle on kept an installed (or running) daemon instead of the
    /// app's bundled one (#665 round 1). On both platforms: that the login
    /// item starts a daemon that is gone, and the way out; on macOS also that
    /// it starts another copy's.
    pub notice: Option<String>,
}

/// The daemon-refresh state for the Settings pane (v1.0/10.3, decision 4). An
/// app update brings a new bundled `proxd`, but the daemon that runs stays the
/// old one, so the app OFFERS to refresh it when the bundled one is newer. A
/// daemon that is not this app's to refresh is never offered one (`external`
/// true ⇒ `refresh_available` false; decision 3).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct ProxdRefreshState {
    /// The version reported by the currently-running daemon (the IPC session's
    /// `daemon_version`), or `None` when not connected.
    pub running_version: Option<String>,
    /// The version of the `proxd` the app would (re)deploy — the resolved
    /// binary's `--version` — or `None` when none resolved, or when `external`.
    pub resolved_version: Option<String>,
    /// Whether the daemon is not this app's to refresh: the connected daemon is
    /// not the login service's, or that service starts another program than this
    /// app's `proxd`. On Linux also: the resolved `proxd` is externally
    /// provided (on `PATH` / a known install location / `PROXENOS_PROXD`)
    /// rather than the AppImage-bundled copy. When true the app never offers a
    /// refresh.
    pub external: bool,
    /// Whether a refresh is offered: the app's bundled `proxd` is strictly
    /// newer than the running daemon, and not `external`.
    pub refresh_available: bool,
}

/// Launch-default state of the loopback inference listener, for the Settings
/// pane's disclosure + OFF switches (v1.0/8r, Finding A; `future/0179`). Read
/// from / written to `http_listen` and `http_listen_require_key` in the CONNECTED daemon's `<state_dir>/config.toml` (the
/// session's resolved state dir, never the default dir blindly — the same rule
/// the `[mesh].relay_selection` surface follows); a change applies on that
/// daemon's next (re)start (there is no runtime reload). Disconnected is a
/// refusal, so the pane renders the section inert rather than toggling.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct EndpointListenStatus {
    /// Whether `config.toml` configures the listener on (an `http_listen`
    /// value is present and non-empty).
    pub enabled: bool,
    /// The configured loopback address when enabled (e.g. `127.0.0.1:8645`).
    /// Enabled without one: the value looks like a key and is not shown.
    pub address: Option<String>,
    /// Whether it asks every caller for its key (`http_listen_require_key`;
    /// absent means yes). The key itself is never in here.
    pub require_key: bool,
}

/// The `[mesh].relay_selection` file posture for the Fleet pane's
/// selection editor (byzantion/6.3, ADR 0021 d3) — read from the
/// CONNECTED daemon's `<state_dir>/config.toml` (the session's resolved
/// state dir), never the default dir blindly. A change applies at the
/// daemon's next restart (`docs/future/0045` records the live-reload
/// upgrade); the tag-98 read reports what the RUNNING daemon captured
/// at startup, so file-vs-running is the pane's staged diff.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct FleetSelectionStatus {
    /// Absolute path of the config file this surface reads/writes —
    /// for error/display copy only.
    pub config_path: String,
    /// Whether the connected daemon's state dir is the per-OS default.
    /// The login service (launchd/systemd) manages the default-dir
    /// daemon, so this gates the in-app restart affordance — never
    /// offer to bounce a daemon other than the one being edited.
    pub default_state_dir: bool,
    /// Whether the file exists, parses, and has a `[mesh]` table.
    /// `false` ⇒ writes refuse (the absent-table refusal) and the
    /// editor disables.
    pub mesh_present: bool,
    /// The configured selection: `None` = the key is absent =
    /// all-authorized (the transparency default); `Some(vec![])` = the
    /// explicit opt-out — the same three-state contract as
    /// [`MeshRelaysView::selection`].
    pub selection: Option<Vec<String>>,
    /// The file exists but is unusable (TOML parse failure, or
    /// `relay_selection` isn't an array of strings): the editor
    /// disables and writes refuse — never clobber. `None` = healthy.
    pub parse_error: Option<String>,
    /// The revision of the bytes this status was read from (a hash, or
    /// `"absent"` for no file). A save carries it back; the app core
    /// refuses with code `conflict` when the file changed since
    /// (release-readiness T4 E, config_write.rs).
    pub revision: String,
}

/// A command failure crossing the webview boundary. `code` carries the
/// daemon's wire error code verbatim when the failure came from IPC
/// (the eight append-only strings), or one of the app-local codes
/// (`"disconnected"`, `"io"`, `"missing_capability"`) when it didn't
/// reach the daemon.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct AppError {
    /// Machine-readable discriminant (wire code or app-local).
    pub code: String,
    /// Human-readable detail.
    pub message: String,
}

impl AppError {
    /// An app-local error (never reached the daemon).
    pub fn local(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// This seat's cumulative per-decision fleet-merge refusal occurrences (the
/// tag-97 read's `merge_refusals` sub-message, repo-correctness hardening).
///
/// A persistent conflict is counted again whenever a later routing decision
/// rebuilds the snapshot, so these are historical event totals rather than a
/// distinct/current-object gauge. Pool and backend ids are freshly minted v4
/// UUIDs, so a collision is a cloned `state.db` or a member claiming an id it
/// does not own — never chance. Advisory diagnostics: the pane renders a
/// notice, it never gates anything. An absent wire sub-message projects to
/// all-zero, the same as "no refusals known".
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct FleetMergeRefusalsView {
    /// Backend-view refusal occurrences because the id was already claimed.
    /// Counts are per-decision increments on a seat that has been up for at
    /// most days — far under 2^53 (the `installed_epoch` precedent).
    #[ts(type = "number")]
    pub backend_id_collisions: u64,
    /// Dependent-pool refusal occurrences after a backend view was refused.
    #[ts(type = "number")]
    pub pools_without_accepted_backend: u64,
    /// Pool-id-collision refusal occurrences.
    #[ts(type = "number")]
    pub pool_id_collisions: u64,
}

/// The seat's own mesh report (byzantion/6.2) — the tag-98 read
/// projected for the Fleet pane. `enabled = false` means no mesh on
/// this daemon (not set up for one, a mesh-less build, or the pre-wire
/// startup window) — a state, never an error; every other field is
/// then its empty default and the pane renders the mesh-off state
/// without touching them. RAM-only advisory throughout (presence/path/
/// RTT are observations, never authorization inputs), and structurally
/// silent about served coordinator traffic (the ADR 0020 ZDR posture).
/// Wire sentinels are normalized here — empty string / zero → `None` —
/// so the frontend never re-interprets them.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshStatusView {
    /// Whether the daemon holds a live mesh supervisor.
    pub enabled: bool,
    /// This seat's device UUID; `None` = not (yet) in the installed set.
    pub device_uuid: Option<String>,
    /// This seat's transport identity, lowercase hex; empty while
    /// `enabled` is false.
    pub endpoint_id: String,
    /// The capability key proxd actually loaded (tag-98 field 9), lowercase
    /// hex: half of the live key pair the rotation check compares.
    pub local_capability_pubkey: String,
    /// This seat's four confirmation words (`proxenos_mesh_cert::
    /// confirmation_words`, ADR 0030 d4), with a UUID prefix when another
    /// loaded seat shares them; `None` without a canonical UUID.
    pub seat_words: Option<SeatWordsView>,
    /// The live key binding and how it compares with this seat's installed
    /// member row (PRD ux.md Q7, D7); `None` while the mesh is off, when
    /// there is nothing to compare.
    pub key_binding: Option<KeyBindingView>,
    /// The installed membership epoch; 0 = nothing installed (the
    /// bootstrap window). Epochs are small integers, far under 2^53.
    #[ts(type = "number")]
    pub installed_epoch: u64,
    /// The CURRENT authorized set, self included (revoked members never
    /// render — filtered at decode).
    pub members: Vec<MeshMemberView>,
    pub relays: MeshRelaysView,
    /// Non-self members with their presence facts; keyed by
    /// `device_uuid`.
    pub peers: Vec<MeshPeerView>,
    pub coordinator: MeshCoordinatorView,
    /// The last time this seat's host woke from sleep; `None` = no
    /// suspend seen since proxd started. A sleeping seat is offline to
    /// the mesh, so this explains peers all going `gone` at once.
    pub last_host_resume: Option<HostResumeView>,
}

/// This seat's most recent wake from host sleep (tag-98 field 11).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct HostResumeView {
    /// RFC 3339, the instant proxd detected the wake.
    pub resumed_at: String,
    /// How long the host was asleep. Far under 2^53.
    #[ts(type = "number")]
    pub slept_secs: u64,
}

/// One installed-set member, verbatim from the snapshot's cert
/// payloads. Carries NO display name — `CertPayload` has none; names
/// are a byzantion/6.4 concern.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshMemberView {
    /// Canonical mesh identity (UUID).
    pub device_uuid: String,
    /// The transport key, lowercase hex.
    pub endpoint_id: String,
    /// The cert's capability pubkey (a 32-byte Ed25519 point), lowercase hex.
    pub capability_pubkey: String,
    /// The seat's user id, as minted.
    pub user_id: String,
    /// Cert expiry, RFC 3339.
    pub not_after: String,
    /// The seat's four confirmation words (see [`SeatWordsView`]).
    pub words: Option<SeatWordsView>,
}

/// A seat's display identity (PRD ux.md D7): the four confirmation words the
/// phone shows for the same UUID, derived in the app core. Words are a
/// display aid, not guaranteed unique: within the loaded seats, a group that
/// shares words gets a UUID prefix long enough to tell them apart (CX-Q07,
/// at least eight hex digits). Every action stays keyed by the full UUID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct SeatWordsView {
    pub words: String,
    /// The distinguishing UUID prefix (hex digits), only for a shared group.
    pub suffix: Option<String>,
}

/// The live key binding of this seat (Q7): the eight key-binding words over
/// the LIVE pair `(endpoint_id, local_capability_pubkey)`, and how that raw
/// pair compares with this seat's own installed member row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct KeyBindingView {
    /// `None` when a live key is missing or invalid, and always under
    /// `Unavailable`: never half an identity.
    pub live_words: Option<String>,
    pub state: KeyBindingState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum KeyBindingState {
    /// Both raw keys equal the installed pair.
    Matches,
    /// One or both live keys differ from the installed pair.
    RotationPending,
    /// The live pair is valid but no installed member carries either live
    /// key: a seat not added yet, or one whose both keys changed (tag 98
    /// cannot tell them apart). Its words are what the phone compares before
    /// approving the ceremony.
    NotInInstalledSet,
    /// A live key, or this seat's installed keys, are missing or invalid:
    /// no match is claimed and no words are shown.
    Unavailable,
}

/// The seat's relay posture: the authorized ceiling, the operator's
/// selection beneath it, the effective intersection, and the two
/// window flags. The byzantion/6.3 selection editor mounts over this.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshRelaysView {
    /// The installed ceiling (ADR 0019), verbatim from the signed
    /// snapshot.
    pub authorized: Vec<MeshRelayAuthorizedView>,
    /// `relay_selection` as configured. `None` = the key is absent =
    /// all-authorized (the transparency default); `Some(vec![])` = the
    /// explicit opt-out-of-every-relay posture. The wire's
    /// `selection_present` marker folds in here and never crosses the
    /// webview boundary.
    pub selection: Option<Vec<String>>,
    /// The effective set (authorized ∩ selected) — what binds and
    /// self-publishes.
    pub effective: Vec<MeshRelayEffectiveView>,
    /// Installed epoch 0: nothing installed, config `relay_urls` in
    /// force.
    pub bootstrap_active: bool,
    /// A nonempty effective set with no relay transport bound — staged
    /// until the daemon restarts (the byzantion/5.3 0→n floor).
    pub staged_rebind: bool,
    /// The bootstrap-window rows (byzantion/10.5a as-built): the config
    /// relays the seat is homed on at epoch 0, classified exactly like
    /// effective rows. A SEPARATE list by construction — an effective row
    /// derives from a ceremony artifact, a bootstrap row from operator
    /// config, and no flag-checking is ever needed to tell them apart.
    /// Empty whenever a ceiling is installed.
    pub bootstrap: Vec<MeshRelayBootstrapView>,
}

/// One authorized relay of the installed ceiling.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshRelayAuthorizedView {
    /// The ceremony name — the selection/display key.
    pub name: String,
    /// The signed raw URL string, byte-exact as minted.
    pub url: String,
    /// The closed role bitflags (`RELAY_ROLE_RELAY` = bit 1); carried
    /// verbatim, unrendered in 6.2.
    pub roles: u32,
    /// Advisory display tag; `None` = unspecified.
    pub region: Option<String>,
}

/// One relay of the effective set, plus its advisory entitlement health
/// (byzantion/10.5a — the tag-98 four-field tail-append, classified).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshRelayEffectiveView {
    pub name: String,
    pub url: String,
    /// Which kind of refusal this relay reported, if any. The classification
    /// happens HERE rather than in the pane so the raw remote text never has
    /// to drive a branch in the view layer (hardening H8).
    pub gate_class: RelayGateClass,
    /// Project-authored copy for `gate_class`, safe to render as the primary
    /// message. `None` when the relay is healthy.
    pub gate_label: Option<String>,
    /// The relay's OWN refusal text, truncated. Remote-authored — render it
    /// as secondary detail (a `title=`), never as the headline, and never as
    /// markup.
    pub gate_detail: Option<String>,
    /// The seat's voucher tier on this relay; `None` = no voucher, or not a
    /// Proxenos-managed relay.
    pub tier: Option<u32>,
    /// That voucher's expiry (RFC 3339); `None` when there is none.
    pub tier_expiry: Option<String>,
}

/// One bootstrap-window relay + its classified health (byzantion/10.5a
/// as-built — the activation-moment rows). Deliberately has NO `name`
/// field: a bootstrap relay has no ceremony name, and a field that cannot
/// be truthful should not exist. Health/classification semantics are
/// identical to [`MeshRelayEffectiveView`].
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshRelayBootstrapView {
    /// The parse-normalized config `relay_urls` entry.
    pub url: String,
    /// See [`MeshRelayEffectiveView::gate_class`].
    pub gate_class: RelayGateClass,
    /// See [`MeshRelayEffectiveView::gate_label`].
    pub gate_label: Option<String>,
    /// See [`MeshRelayEffectiveView::gate_detail`] (remote-authored;
    /// tooltip-only, never the headline — hardening H8).
    pub gate_detail: Option<String>,
    /// See [`MeshRelayEffectiveView::tier`].
    pub tier: Option<u32>,
    /// See [`MeshRelayEffectiveView::tier_expiry`].
    pub tier_expiry: Option<String>,
}

/// How a relay's refusal reads — the closed enum the Fleet pane branches on
/// (byzantion/10.5a, contract resolution 3).
///
/// The three arms surface in three DIFFERENT places, which is the whole point
/// of classifying rather than printing `gate_reason`: only `Entitlement` is
/// a refusal over the voucher, so only it raises the pane's banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum RelayGateClass {
    /// Connected, or never sampled — nothing to report.
    None,
    /// `entitlement:` — the relay refused this mesh over its voucher: there is
    /// none, it has expired, or the relay does not accept it. The ONE class
    /// that raises the pane's banner on missing access.
    Entitlement,
    /// `unauthorized:` — membership, warming contention or a full mesh. A real
    /// problem, but telling this operator that the mesh has no access would be a
    /// WRONG answer, not merely an unhelpful one: it may well have it.
    Unauthorized,
    /// Anything else — a transport failure, a rate limit, an unrecognized
    /// string. Rendered causally and neutrally: the seat saw a failure, it did
    /// not learn that a relay refused this mesh.
    Transient,
}

/// One peer row: presence + reason + the RAM-only 6.1 retentions
/// (last-transition timestamp, last-sampled path). A member with no
/// connection history reads `gone` with every optional field `None` —
/// never an error. A gone peer may retain its last path (the
/// offline-demo datum).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshPeerView {
    /// Canonical mesh identity (UUID) — the row key.
    pub device_uuid: String,
    /// The transport key, lowercase hex.
    pub endpoint_id: String,
    /// Presence fold discriminant: `"up"` | `"degraded"` | `"gone"`
    /// (append-only, mirroring the supervisor's set).
    pub presence: String,
    /// Raw `GoneReason` string (append-only vocab, possibly
    /// parametrized — e.g. `peer_closed(code=…, reason=…)`); `None`
    /// unless gone with a recorded reason.
    pub gone_reason: Option<String>,
    /// RFC 3339 timestamp of the last presence transition; `None` =
    /// never observed.
    pub last_transition_at: Option<String>,
    /// Advisory smoothed RTT in ms; `None` = unmeasured (wire 0).
    pub rtt_ms: Option<u32>,
    /// Last-sampled path kind: `"direct"` | `"relay"` | `"mixed"` |
    /// `"unknown"` (append-only, the path_report vocabulary); `None` =
    /// never sampled.
    pub path_kind: Option<String>,
    /// The relay URL accompanying relay-involved path kinds.
    pub relay_url: Option<String>,
    /// The advisory directory flag: the peer advertises the fleet
    /// inference service.
    pub advertises_inference: bool,
    /// The peer's four confirmation words (see [`SeatWordsView`]).
    pub words: Option<SeatWordsView>,
}

/// The coordinator surface: whether THIS seat serves
/// `proxenos/coord/1`, and its own client-side targets. Deliberately
/// nothing about served clients (no fetcher roster — ZDR).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshCoordinatorView {
    pub serving: bool,
    /// The epoch a fetch would serve = the installed epoch; 0 when
    /// serving with nothing installed yet.
    #[ts(type = "number")]
    pub served_epoch: u64,
    pub connections: Vec<MeshCoordinatorConnView>,
}

/// One of the seat's OWN client-side coordinator targets.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MeshCoordinatorConnView {
    /// The target's transport key, lowercase hex.
    pub endpoint_id: String,
    /// `"static"` (config) | `"derived"` (directory-learned).
    pub origin: String,
    /// A live session exists (advisory).
    pub connected: bool,
}

/// One relay row of a compose draft (byzantion/6.4): the operator's
/// requested ceiling entry, `{name, url, region?}` exactly as the v3
/// ceremony request emits it — `roles` never appears (mint force-stamps
/// it). Crosses the boundary inbound, hence `Deserialize`.
#[derive(Debug, Clone, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CeremonyRelayInput {
    /// The stable ceremony name — the diff/display key.
    pub name: String,
    /// The raw URL string (signed byte-exact if minted).
    pub url: String,
    /// Advisory display tag; `None` = unspecified (an empty value
    /// normalizes to `None` at the boundary).
    pub region: Option<String>,
}

/// The compose preview (byzantion/6.4): mint-mirror validation, the
/// diff-from-current as relay rows, and the seat's root fingerprint for
/// the mandatory phone comparison. The replay digest is deliberately
/// NOT here — it is phone-internal by design.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CeremonyPreview {
    /// Mint-mirror refusals (UX-loud pre-validation; the cert crate
    /// re-validates authoritatively at mint). Empty = composable.
    pub errors: Vec<String>,
    /// Requested-vs-installed ceiling, keyed by stable name.
    pub rows: Vec<CeremonyDiffRow>,
    /// The requested ceiling is empty — the explicit LAN-only posture;
    /// compose refuses without the confirmation.
    pub lan_only: bool,
    /// Member names exactly as the request will emit them: verbatim
    /// `device_uuid`s from the installed set (the phone-baseline names;
    /// the phone diff renders any mismatch as member churn).
    pub member_names: Vec<String>,
    /// The installed epoch the baseline was read at (display only —
    /// the request itself stays epoch-free; the signer owns epoch
    /// monotonicity).
    #[ts(type = "number")]
    pub baseline_epoch: u64,
    /// `sha256(root-pub bytes)[..8]` as four hex groups (the RootQR
    /// recipe); `None` when unreadable — see `fingerprint_error`.
    pub fingerprint: Option<String>,
    /// Why the fingerprint is unavailable; `None` = healthy.
    pub fingerprint_error: Option<String>,
}

/// One row of the requested-vs-installed relay diff. Keyed by the
/// stable name: URL rotation or a region change under a name is a
/// CHANGED row, never remove+re-add (the phone's diff discipline).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CeremonyDiffRow {
    /// `"added"` | `"removed"` | `"changed"` | `"unchanged"`.
    pub kind: String,
    pub name: String,
    /// The requested entry; `None` on removed rows.
    pub url: Option<String>,
    pub region: Option<String>,
    /// The installed-ceiling entry; `None` on added rows.
    pub prior_url: Option<String>,
    pub prior_region: Option<String>,
}

/// Outcome of compose-and-save. `path: None` = the operator canceled
/// the save dialog (a state, not an error).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CeremonyComposed {
    pub path: Option<String>,
}

/// One deterministic style-lint check on a staged response (commit
/// drafts only — an objective layer under the human read).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct StageLintCheck {
    /// The check's label (e.g. `"conventional prefix"`).
    pub name: String,
    /// Whether the draft passed it.
    pub ok: bool,
}

/// One model's output in a stage run, with the per-generation metrics
/// the `offload stage --json` mirror carries. Richer runtime metrics
/// (where it ran, memory footprint, calibrated throughput) are joined
/// client-side against the pools/backends inventory by
/// `resolved_model` → `PoolView.model_variant_id`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct StageResponse {
    /// Display label — the model id, or the reference's name.
    pub label: String,
    /// `"local"` (a Proxenos-routed model) or `"reference"` (a Claude
    /// subscription / aliased reference).
    pub kind: String,
    /// Backend-reported resolved model id — the join key into the pools
    /// inventory. `None` for a `claude -p` reference (no id is returned).
    pub resolved_model: Option<String>,
    /// The response's output text (markdown).
    pub text: String,
    /// Round-trip latency in ms; `None` only on a reference spawn failure.
    #[ts(type = "number | null")]
    pub latency_ms: Option<u64>,
    /// Backend-reported input tokens; `None` if absent.
    #[ts(type = "number | null")]
    pub input_tokens: Option<u64>,
    /// Backend-reported output tokens; `None` if absent.
    #[ts(type = "number | null")]
    pub output_tokens: Option<u64>,
    /// Whether the output hit the max-tokens cap.
    pub truncated: bool,
    /// Whether this response errored (the message is carried in `text`).
    pub error: bool,
    /// Style-lint checks (commit-draft task, non-error responses only);
    /// `None` otherwise.
    pub lint: Option<Vec<StageLintCheck>>,
}

/// The frontier critic's ranking of a stage run. The winner is named
/// inside `text` ("Winner: …"), faithful to the markdown report.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CriticResult {
    /// The critic model as requested (`--critic-model`, e.g. `claude-opus-4-8`
    /// or a local model id); `None` = the claude default.
    pub model: Option<String>,
    /// The resolved critic version (e.g. `claude-opus-4-8-…`) or local model
    /// id; `None` if it couldn't be determined.
    pub resolved_model: Option<String>,
    /// The winning candidate's label; `None` if the critic named none.
    pub winner: Option<String>,
    /// Per-candidate structured scores (merged into the pane's table by
    /// matching `model` to `StageResponse.label`). Empty when the critic
    /// output couldn't be parsed — then `text` holds the raw verdict.
    pub rankings: Vec<CriticRanking>,
    /// The critic's raw text — a markdown table for the CLI `stage --critic`
    /// path, or the raw JSON / fallback for the app's `critic` command.
    pub text: String,
    /// Whether the critic call errored.
    pub error: bool,
}

/// One candidate's row in the critic's structured ranking.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CriticRanking {
    /// The candidate's label (matches `StageResponse.label`).
    pub model: String,
    /// The critic's 1–10 score.
    pub score: f64,
    /// One-line rationale.
    pub rationale: String,
}

/// A completed stage run, projected for the critic pane (dev-only,
/// v1.0/8r follow-on). A faithful mirror of `offload stage --json` — the
/// same data the markdown report renders, structured for the UI.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct StageResult {
    /// The task template that ran (`"draft-commit"` | `"draft-pr"` |
    /// `"summarize"`).
    pub task: String,
    /// Whether commit-draft style-lint applies (task is `draft-commit`).
    pub lint_commit: bool,
    /// The local model set that ran (resolved stage models, run order).
    pub models: Vec<String>,
    /// Reference mode (`"claude-cli"` | `"none"` | a Proxenos alias/id).
    pub reference_mode: String,
    /// The reference model slots that ran (the claude-cli ladder; empty
    /// = the single default reference).
    pub reference_models: Vec<String>,
    /// Every response (locals then references), in render order.
    pub responses: Vec<StageResponse>,
    /// The critic ranking; `None` when `--critic` was off or nothing was
    /// rankable.
    pub critic: Option<CriticResult>,
}

/// The critic pane's stage request — the knob set the operator chose. Both
/// the command input and (round-tripped) the run's parameters, hence
/// `Deserialize`.
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct StageRequest {
    /// Task template (`"draft-commit"` | `"draft-pr"` | `"summarize"`).
    pub task: String,
    /// Comparison model set (ids/aliases); empty = the offload default set.
    pub models: Vec<String>,
    /// Reference mode (`"claude-cli"` | `"none"` | a Proxenos alias/id).
    pub reference_mode: String,
    /// Reference model ladder (claude-cli only; comma-joined for the CLI).
    pub reference_models: Vec<String>,
    /// Whether to run the frontier critic.
    pub critic: bool,
    /// The critic model; `None` = the claude default.
    pub critic_model: Option<String>,
    /// The user input (diff/text) piped to offload on stdin.
    pub input: String,
}

/// The two-phase critic request — rank already-generated candidates without
/// regenerating them (so the critic model can be swapped + re-run freely).
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CriticRequest {
    /// Task template (drives the critic's format rubric).
    pub task: String,
    /// The critic model (a Claude version or a local model id).
    pub critic_model: Option<String>,
    /// Where the critic runs: `"claude-cli"` (subscription) or `"proxenos"`
    /// (a local/endpoint model).
    pub critic_via: String,
    /// The original input (diff/text) the candidates drafted from.
    pub input: String,
    /// The candidates to rank (label + output text).
    pub candidates: Vec<CriticCandidate>,
}

/// One candidate handed to the critic (label + its output text).
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct CriticCandidate {
    pub label: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Grants pane (gortyn/1.1) — the installed-grants read (tag 99) projected.
//
// Two conventions here differ from the rest of this module, both deliberate:
//
// 1. **Unbounded `u64`s cross as DECIMAL STRINGS, not numbers.**
//    `#[ts(type = "number")]` changes only the generated *declaration* — serde
//    still emits a JSON number, and `JSON.parse` rounds past 2^53. Grant
//    timestamps and staleness values are signer- or operator-supplied and have
//    no such ceiling (`GRANT_MAX_VALIDITY_SECS` bounds a window's LENGTH, not
//    its endpoints), so two distinct records could render identically. The one
//    exception is `seq`, capped at `GRANT_SET_MAX_SEQ = 2^53 - 1` at mint AND
//    at verify precisely so the ceremony rail's JSON survives losslessly.
//    Every classification is computed in Rust against the `u64`s, so no
//    comparison moves to JS; these strings are for display only.
//
// 2. **Nothing here is an authorization answer.** The read is an inventory of
//    what is INSTALLED, not of what authorizes this seat: a fleet-wide set
//    carries other seats' records verbatim. Fields are named for what they
//    observe (`within_validity_window`, `seat_match`) rather than what an
//    operator might wish they summarised.
// ---------------------------------------------------------------------------

/// Which half of the staleness `min()` is binding.
///
/// The wire carries both inputs rather than a "from_signer" bool, because
/// equality means BOTH bind and a bool could not say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum CeilingBound {
    /// The signer's declared cadence is tighter.
    Signer,
    /// This seat's configured ceiling is tighter, or the signer declared none.
    Local,
    /// They are equal — both bind.
    Both,
}

/// Where `evaluated_at_unix` falls relative to a record's signed window.
///
/// Derived from the two signed timestamps, and therefore also the CROSS-CHECK
/// against the wire's own `within_validity_window`: a disagreement is a
/// protocol defect, surfaced as [`BindingView::Inconsistent`] rather than
/// resolved in favour of either side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum WindowState {
    /// `not_before` has not arrived yet.
    Scheduled,
    /// Inside `[not_before, expires_at)`.
    InWindow,
    /// At or past `expires_at`.
    Expired,
}

/// How a record's signed identity compares with this seat's own resolution.
///
/// Tri-state, not a bool: `Different` and `LocalUnresolved` are different
/// operator situations ("this grant names another machine" vs "this machine
/// cannot say which machine it is"), and collapsing them would force the
/// frontend to re-read a root sentinel to tell them apart.
///
/// A match is NOT applicability — that additionally needs class, membership,
/// binding coverage, posture, freshness and budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum IdentityMatch {
    /// The signed value equals this seat's resolved value.
    Matches,
    /// The signed value names something else.
    Different,
    /// This seat resolved no value, so nothing can be compared.
    LocalUnresolved,
}

/// One provider scope inside an `inference-egress` binding.
///
/// The wildcard bits ride as explicit booleans. Collapsing "any" into an empty
/// list would reintroduce the exact defect the binding format refuses:
/// wildcards are affirmative bits, never an absence of members.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct ProviderScopeView {
    /// Backend-kind discriminant (an OPEN vocabulary — an unknown provider
    /// matches nothing rather than refusing).
    pub provider: String,
    /// Any endpoint host for this provider.
    pub any_endpoint_host: bool,
    /// The one authorized endpoint host; `None` iff `any_endpoint_host`.
    pub endpoint_host: Option<String>,
    /// Any model for this provider.
    pub any_model: bool,
    /// The authorized models; empty iff `any_model`.
    pub models: Vec<String>,
}

/// A record's binding, interpreted.
///
/// Decoded with the SAME codecs the enforcement path uses
/// (`proxenos_grants::decode_binding` behind
/// `proxenos_mesh_cert::resolve_grant_profile`) — a display-side decoder would
/// be a policy fork wearing a diagnostic's clothes.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub enum BindingView {
    /// The response contradicts itself about this record. Never resolved in
    /// favour of either side: a flag disagreeing with its own signed timestamps
    /// (in either direction), or bytes carried on a record the response says it
    /// withheld, is a protocol defect, and rendering it as a legitimate state
    /// would hide exactly the class of fault this surface exists to expose.
    ///
    /// Note the asymmetry, which is deliberate: bytes ride only when
    /// `within_validity_window`, but an in-window record with EMPTY bytes is
    /// not a contradiction — it is a signed-empty binding, and it belongs in
    /// [`BindingView::Malformed`].
    Inconsistent { detail: String },
    /// Outside its validity window, so the binding was not carried.
    ///
    /// `valid_at` is the only door to a binding, deliberately: it makes a
    /// forgotten expiry check a compile-time failure for every enforcement
    /// caller. The honest cost is that scheduled and expired records cannot be
    /// fully inspected.
    Withheld,
    /// SSH stream admission. Note there are NO wildcard bits: "any dialer" is
    /// deliberately inexpressible in this class.
    SshAdmission {
        dialer_device_uuids: Vec<String>,
        target_services: Vec<String>,
    },
    /// ssh-agent signing.
    SshSigning {
        /// A distinct authorization, NOT a wildcard: the seat's own agent may
        /// request signatures.
        allow_self_requester: bool,
        requester_device_uuids: Vec<String>,
        key_fingerprints: Vec<String>,
        /// Closed vocabulary (`userauth` | `sshsig`).
        kinds: Vec<String>,
        any_user: bool,
        users: Vec<String>,
        any_destination: bool,
        dest_hostkey_fingerprints: Vec<String>,
        /// A distinct authorization, NOT a wildcard: destinations whose host
        /// key this seat cannot identify at all.
        allow_unbound_destination: bool,
        sshsig_namespaces: Vec<String>,
    },
    /// Hosted inference egress.
    InferenceEgress {
        scopes: Vec<ProviderScopeView>,
        any_request_class: bool,
        /// Closed vocabulary (`small` | `mid` | `large` | `frontier`),
        /// resolved against the LIVE class table at request time.
        request_classes: Vec<String>,
    },
    /// The class is registered but has no binding codec — and no consumer:
    /// `privileged-command` has no `ClassOperation` variant, so no enforcement
    /// path can reach it. Designed-only, not an error.
    NoCodec,
    /// The `(class, format_version)` pair is not one this build can interpret
    /// — a newer signer than this app, not a malformed binding.
    Unsupported { error: String },
    /// The bytes are present and in-window but do not decode as this class's
    /// binding. Includes a signed-EMPTY binding, which is legal at the cert
    /// layer (which cannot interpret one) and refused by every launch class.
    Malformed { error: String },
}

/// One verified record, as the root signed it plus this seat's read-time
/// observations. Nothing here is an authorization answer.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct InstalledGrantRecordView {
    pub grant_id: String,
    /// The AUTHORITATIVE class identity; the codec is selected from this pair,
    /// never from `grant_class`.
    pub class_discriminant: u32,
    pub record_format_version: u32,
    /// Display text; `None` when the daemon could not resolve the discriminant
    /// (it refuses to invent a name). Render the discriminant instead.
    pub grant_class: Option<String>,
    /// The SIGNED subject and seat — the signer's statement, not this seat's
    /// live resolution.
    pub subject_user: String,
    pub seat_device_uuid: String,
    /// How each compares with this seat's own resolved identity.
    pub seat_match: IdentityMatch,
    pub subject_match: IdentityMatch,
    /// Unix seconds as decimal strings (see the module note).
    pub not_before_unix: String,
    pub expires_at_unix: String,
    /// Where `evaluated_at_unix` falls in the signed window.
    pub window_state: WindowState,
    /// The wire's own window verdict, carried verbatim so a client can see the
    /// input to the consistency cross-check rather than only its result.
    pub within_validity_window: bool,
    /// The counted budget's LIMIT; `None` = uncounted (unbounded within the
    /// window), never exhausted. What has been SPENT is not on this wire and
    /// cannot be: reading it would mean widening the frozen `GrantLedger` seam
    /// with a method whose "verify must never call this" guarantee is
    /// load-bearing.
    pub use_limit: Option<u32>,
    /// The grant is an ALLOWANCE: it authorizes only through a live human
    /// approval at the seat (ADR 0034, ratified at gortyn/phase-6). At posture
    /// `on`, a sign that only an allowance covers asks the person at this seat
    /// when the sandbox's approval axis is `prompt`, a factor is enrolled and
    /// the helper is available (`verify.rs` `NeedsApproval`); at `audit` an
    /// eligible would-be ask is logged and spends a use without asking; at
    /// `off` signing is not evaluated. A covering standing record needs no
    /// ask. This read does NOT report factor readiness, so nothing here says
    /// whether this seat can ask.
    pub human_in_loop: bool,
    /// The signed window is longer than this class will ever honour.
    ///
    /// `class_max_validity_secs` is checked at `verify`, NOT by the cert layer,
    /// so such a record is legitimately signed, installed, current and
    /// decodable while every enforcement attempt refuses it.
    ///
    /// `None` — no claim — in the two cases with nothing to compare against:
    /// a class this build cannot resolve, and a class whose ceiling is ZERO
    /// (`privileged-command`, which has no enforcement point at all, so
    /// comparing arithmetically would flag every such record as over a limit
    /// that no window could satisfy).
    pub class_window_exceeded: Option<bool>,
    /// The binding, interpreted.
    pub binding: BindingView,
}

/// The installed set's own facts. Present only when a set is installed.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct InstalledGrantSetView {
    /// The authority-scoped monotonic sequence the install gate keys on.
    ///
    /// The ONE numeric `u64` on this surface: `GRANT_SET_MAX_SEQ` is `2^53 - 1`,
    /// enforced at mint AND at verify so the ceremony rail's JSON round-trips
    /// losslessly — which makes it exactly the JS-safe range.
    #[ts(type = "number")]
    pub seq: u64,
    /// The SET's format version, independent of any record's.
    pub set_format_version: u32,
    /// Unix seconds as a decimal string.
    pub issued_at_unix: String,
    /// `evaluated_at - issued_at`, saturating and server-computed. Never
    /// recomputed client-side.
    pub age_secs: String,
    /// The freshness verdict from the SAME predicate enforcement uses.
    pub stale: bool,
    /// Forward-dated beyond `GRANT_SET_FORWARD_SKEW_SECS` — the honest reading
    /// of `age_secs == 0` with `stale`. NOT "not forward-dated" when false:
    /// forward-dating *within* the allowance is indistinguishable, by design,
    /// from a set composed this second.
    pub forward_dated_beyond_skew: bool,
    /// The signer-declared refresh cadence; `None` = none declared.
    pub refresh_interval_secs: Option<String>,
    /// `min(signer-declared, locally-configured)` — the ceiling `stale` was
    /// computed against.
    pub effective_staleness_secs: String,
    /// Which half of that `min()` binds.
    pub ceiling_bound: CeilingBound,
    /// The seat this set is complete FOR; `None` = fleet-wide.
    pub scope_device_uuid: Option<String>,
    /// Records dropped at verify for a bad signature, a bad shape, or an
    /// ambiguous wrapper. Nonzero means a grant the operator believes they
    /// issued will never be honoured here.
    pub dropped_unverifiable: u32,
    /// Grant ids that appeared more than once; EVERY copy of each was dropped.
    pub dropped_duplicate_ids: Vec<String>,
    /// EVERY record that verified, in the SIGNED order — never sorted, never
    /// filtered. A fleet-wide set carries other seats' records and they appear
    /// here verbatim.
    pub records: Vec<InstalledGrantRecordView>,
}

/// The Grants pane's whole frame: the plane's own facts, plus the installed
/// set if there is one.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct InstalledGrantsView {
    /// The ONE clock sample the whole frame answers about, as a decimal
    /// string. Every per-record time renders against THIS, not the client
    /// clock — two clocks in one frame would let a row read "expired" beside a
    /// decoded binding.
    pub evaluated_at_unix: String,
    /// `off` | `audit` | `on` (append-only). An unrecognized value renders
    /// verbatim with no gloss.
    pub posture: String,
    /// This seat's configured staleness ceiling, before signer narrowing.
    pub configured_staleness_secs: String,
    /// What this seat resolved ITSELF as; `None` when ZERO bindings match this
    /// endpoint OR more than one — a tie returns none by the same fail-closed
    /// rule, since picking either would let the seat claim a name the fleet did
    /// not uniquely give it. NOT simply "not enrolled".
    pub local_device_uuid: Option<String>,
    /// The plane's latched subject user; `None` = no SOLE seat owner (an empty
    /// OR an ambiguous users table). Not a permissive default: an unownable
    /// seat fails every subject check.
    pub latched_subject_user: Option<String>,
    /// `None` = nothing installed — never delivered, parked for want of a
    /// membership snapshot, or every candidate refused. A state, never an
    /// error; the fields above stay meaningful because they describe the
    /// PLANE, which exists on every seat including a mesh-less one.
    pub installed_set: Option<InstalledGrantSetView>,
    /// The other machines of the installed member list, by device UUID; empty without
    /// one.
    pub members: Vec<MemberSignedStateView>,
}

/// What another machine of the mesh has, by its own last answer, against what decides on
/// this seat (`future/0102`). `None` in a field = not known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct MemberSignedStateView {
    pub device_uuid: String,
    /// Its four confirmation words (see [`SeatWordsView`]).
    pub words: Option<SeatWordsView>,
    pub connected: bool,
    /// When it last answered, a decimal string; `None` = never since proxd started.
    pub last_exchange_at_unix: Option<String>,
    /// Whether it gives its member list and its grant set to others.
    pub serves_signed_state: Option<bool>,
    /// A guess: somebody on the way can forge what it goes by.
    pub older_build_suspected: bool,
    /// `off` | `audit` | `on` (append-only).
    pub posture: Option<String>,
    /// `None` = neither it nor this seat has one. The same for `set`.
    pub list: Option<SignedArtifactStateView>,
    pub set: Option<SignedArtifactStateView>,
}

/// A member list or a grant set of another machine, against this seat's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct SignedArtifactStateView {
    /// Append-only (ipc.proto, `SignedArtifactStateProto`). One that this app does not
    /// know is shown as such.
    pub state: String,
    /// The number of the one it has, a decimal string: the other machine chose it.
    pub seq: Option<String>,
    /// A word of proxd's; `None` = none, or one that proxd does not know.
    pub reason: Option<String>,
}
