// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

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
    RecipeLaunch { sandbox_id: String },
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
    /// `"decided"` | `"no_eligible"` | `"unresolved"`.
    pub outcome: String,
    /// The selected pool; `None` unless decided.
    pub selected_pool_id: Option<String>,
    /// The preset that scored (or would have); `None` when unresolved.
    pub preset: Option<String>,
    /// Chain length (decided) / near-miss count (no_eligible) / 0.
    pub candidate_count: u32,
    /// Structural attribution: `"host-loopback"` / `"sandbox:<id>"`;
    /// `None` for a dry-run.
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

/// The six-factor score breakdown for one dry-run candidate (each a
/// weighted contribution; `total` is their sum — the ranking key).
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export, export_to = "../../src/lib/bindings/")]
pub struct RouteFactors {
    pub residency: f64,
    pub locality: f64,
    pub cost: f64,
    pub throughput: f64,
    pub headroom: f64,
    pub capability: f64,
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
    /// `"modality"`, `"hosted_gate"`, `"flavor"`).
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
