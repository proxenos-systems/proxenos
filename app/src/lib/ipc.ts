// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Typed wrappers over the Tauri invoke boundary — the only place the
// frontend names a command string. Types come from src/lib/bindings/,
// generated from the Rust DTOs by ts-rs (`cargo test -p proxenos-app
// --lib`); CI fails on drift, so these imports are always in sync with
// the daemon-side definitions.

import { invoke, type Channel } from "@tauri-apps/api/core";
import type { DaemonStatus } from "./bindings/DaemonStatus";
import type { AppError } from "./bindings/AppError";
import type { SessionCapability } from "./bindings/SessionCapability";
import type { BackendView } from "./bindings/BackendView";
import type { PoolView } from "./bindings/PoolView";
import type { JobView } from "./bindings/JobView";
import type { RouteDecision } from "./bindings/RouteDecision";
import type { RouteAlias } from "./bindings/RouteAlias";
import type { DryRunOutcome } from "./bindings/DryRunOutcome";
import type { CredentialView } from "./bindings/CredentialView";
import type { CredentialUsageEvent } from "./bindings/CredentialUsageEvent";
import type { RecipeListView } from "./bindings/RecipeListView";
import type { RecipeView } from "./bindings/RecipeView";
import type { RecipeWriteCheck } from "./bindings/RecipeWriteCheck";
import type { AllowedDestinationView } from "./bindings/AllowedDestinationView";
import type { EgressGroupView } from "./bindings/EgressGroupView";
import type { EgressGroupPresenceView } from "./bindings/EgressGroupPresenceView";
import type { EgressGroupToggleView } from "./bindings/EgressGroupToggleView";
import type { RowMembershipView } from "./bindings/RowMembershipView";
import type { SandboxView } from "./bindings/SandboxView";
import type { RecipeLaunchEvent } from "./bindings/RecipeLaunchEvent";
import type { LaunchMountArg } from "./bindings/LaunchMountArg";
import type { LaunchPlanView } from "./bindings/LaunchPlanView";
import type { LaunchRoleView } from "./bindings/LaunchRoleView";
import type { AppPrefsView } from "./bindings/AppPrefsView";
import type { MemoryOvercommit } from "./bindings/MemoryOvercommit";
import type { ModelServerLook } from "./bindings/ModelServerLook";
import type { LaunchAgentStatus } from "./bindings/LaunchAgentStatus";
import type { ProxdRefreshState } from "./bindings/ProxdRefreshState";
import type { EndpointListenStatus } from "./bindings/EndpointListenStatus";
import type { FleetSelectionStatus } from "./bindings/FleetSelectionStatus";
import type { InstalledGrantsView } from "./bindings/InstalledGrantsView";
import type { MemberSignedStateView } from "./bindings/MemberSignedStateView";
import type { FleetMergeRefusalsView } from "./bindings/FleetMergeRefusalsView";
import type { MeshStatusView } from "./bindings/MeshStatusView";
import type { MeshMemberView } from "./bindings/MeshMemberView";
import type { MeshRelaysView } from "./bindings/MeshRelaysView";
import type { MeshRelayAuthorizedView } from "./bindings/MeshRelayAuthorizedView";
import type { MeshRelayBootstrapView } from "./bindings/MeshRelayBootstrapView";
import type { MeshRelayEffectiveView } from "./bindings/MeshRelayEffectiveView";
import type { RelayGateClass } from "./bindings/RelayGateClass";
import type { MeshPeerView } from "./bindings/MeshPeerView";
import type { SeatWordsView } from "./bindings/SeatWordsView";
import type { KeyBindingView } from "./bindings/KeyBindingView";
import type { KeyBindingState } from "./bindings/KeyBindingState";
import type { MeshCoordinatorView } from "./bindings/MeshCoordinatorView";
import type { MeshCoordinatorConnView } from "./bindings/MeshCoordinatorConnView";
import type { CeremonyRelayInput } from "./bindings/CeremonyRelayInput";
import type { CeremonyPreview } from "./bindings/CeremonyPreview";
import type { CeremonyDiffRow } from "./bindings/CeremonyDiffRow";
import type { CeremonyComposed } from "./bindings/CeremonyComposed";
import type { StageRequest } from "./bindings/StageRequest";
import type { StageResult } from "./bindings/StageResult";
import type { StageResponse } from "./bindings/StageResponse";
import type { CriticResult } from "./bindings/CriticResult";
import type { CriticRanking } from "./bindings/CriticRanking";
import type { CriticRequest } from "./bindings/CriticRequest";
import type { StageLintCheck } from "./bindings/StageLintCheck";

export type {
  DaemonStatus,
  AppError,
  SessionCapability,
  BackendView,
  PoolView,
  JobView,
  RouteDecision,
  RouteAlias,
  DryRunOutcome,
  CredentialView,
  CredentialUsageEvent,
  RecipeListView,
  RecipeView,
  RecipeWriteCheck,
  AllowedDestinationView,
  EgressGroupView,
  EgressGroupPresenceView,
  EgressGroupToggleView,
  RowMembershipView,
  SandboxView,
  RecipeLaunchEvent,
  LaunchMountArg,
  LaunchPlanView,
  LaunchRoleView,
  AppPrefsView,
  MemoryOvercommit,
  ModelServerLook,
  LaunchAgentStatus,
  ProxdRefreshState,
  EndpointListenStatus,
  FleetSelectionStatus,
  InstalledGrantsView,
  MemberSignedStateView,
  FleetMergeRefusalsView,
  MeshStatusView,
  MeshMemberView,
  MeshRelaysView,
  MeshRelayAuthorizedView,
  MeshRelayBootstrapView,
  MeshRelayEffectiveView,
  RelayGateClass,
  MeshPeerView,
  SeatWordsView,
  KeyBindingView,
  KeyBindingState,
  MeshCoordinatorView,
  MeshCoordinatorConnView,
  CeremonyRelayInput,
  CeremonyPreview,
  CeremonyDiffRow,
  CeremonyComposed,
  StageRequest,
  StageResult,
  StageResponse,
  CriticResult,
  CriticRanking,
  CriticRequest,
  StageLintCheck,
};

/** Connect to the daemon and open a session. `stateDir` overrides the
 * default per-OS state directory for socket discovery. */
export function daemonConnect(stateDir?: string): Promise<DaemonStatus> {
  return invoke<DaemonStatus>("daemon_connect", { stateDir: stateDir ?? null });
}

/** Whether a daemon listens on the socket path that all daemons of this user
 * share, whatever their state folder. */
export function daemonSocketTaken(): Promise<boolean> {
  return invoke<boolean>("daemon_socket_taken");
}

/** Current connection snapshot; pings so a dead daemon reads as
 * disconnected. */
export function daemonStatus(): Promise<DaemonStatus> {
  return invoke<DaemonStatus>("daemon_status");
}

/** Close the session (if any). */
export function daemonDisconnect(): Promise<DaemonStatus> {
  return invoke<DaemonStatus>("daemon_disconnect");
}

/** The session's capabilities (capability discovery — what this
 * session holds). Rejects with `disconnected` when no session is
 * open. */
export function daemonCapabilities(): Promise<SessionCapability[]> {
  return invoke<SessionCapability[]>("daemon_capabilities");
}

/** Registered backends with their advisory liveness facts. */
export function backendsList(): Promise<BackendView[]> {
  return invoke<BackendView[]>("backends_list");
}

/** All pools, disabled included, with effective class joined in. */
export function poolsList(): Promise<PoolView[]> {
  return invoke<PoolView[]>("pools_list");
}

/** Enable or disable a pool (the operator axis). */
export function poolSetEnablement(
  poolId: string,
  enabled: boolean,
): Promise<void> {
  return invoke<void>("pool_set_enablement", { poolId, enabled });
}

/** Set (one of "small"|"mid"|"large"|"frontier") or clear (null) a
 * model's class override. Per-model: every pool serving the model is
 * affected. */
export function classOverrideSet(
  modelVariantId: string,
  klass: string | null,
): Promise<void> {
  return invoke<void>("class_override_set", { modelVariantId, class: klass });
}

/** Submit an async pool calibration; returns the job id. Progress
 * arrives as `job-changed` events (see jobs.svelte.ts). */
export function calibrateSubmit(poolId: string): Promise<string> {
  return invoke<string>("calibrate_submit", { poolId });
}

/** This session's jobs, submission-ordered. */
export function jobsList(): Promise<JobView[]> {
  return invoke<JobView[]>("jobs_list");
}

/** `route.decided` audit entries with sequence > sinceSequence,
 * ascending, capped per page — a full page means "page again". */
export function routeDecisionsRecent(
  sinceSequence: number,
  limit: number,
): Promise<RouteDecision[]> {
  return invoke<RouteDecision[]>("route_decisions_recent", {
    sinceSequence,
    limit,
  });
}

/** Whether oMLX.app is installed (the tenet-1 deep-link affordance). */
export function omlxDetect(): Promise<boolean> {
  return invoke<boolean>("omlx_detect");
}

/** Look for a model server at `address`, or without one at each default
 * address: one answer for each. A server counts only by its own model list.
 * Registers nothing; nobody there is an answer, not an error. */
export function modelServerLook(address?: string): Promise<ModelServerLook[]> {
  return invoke<ModelServerLook[]>("model_server_look", {
    address: address ?? null,
  });
}

/** Register a detected local engine (`mlx` | `lm_studio`) as a local
 * backend (idempotent at the same endpoint+kind); resolves to the backend
 * id. Pools follow within a probe interval. */
export function localEngineRegister(
  engine: string,
  endpoint?: string,
): Promise<string> {
  return invoke<string>("local_engine_register", {
    engine,
    endpoint: endpoint ?? null,
  });
}

/** Configure a hosted provider in one step: enroll the key + register
 * the backend with a bind-time credential ref. `modelFilter` (prefix
 * matches) bounds the pool set. Resolves to the backend id. The broker
 * refuses `sk-ant-oat*` subscription tokens. */
export function hostedRegister(args: {
  provider: string;
  apiKey: string;
  modelFilter: string[];
}): Promise<string> {
  return invoke<string>("hosted_register", args);
}

/** Open oMLX.app — "Manage in oMLX". */
export function omlxOpen(): Promise<void> {
  return invoke<void>("omlx_open");
}

/** Host physical memory in bytes (single-node v1.0: every local
 * backend's machine total). Null if unreadable. */
export function hostMemoryTotal(): Promise<number | null> {
  return invoke<number | null>("host_memory_total");
}

/** This app bundle's own version (for the Settings facts + version-skew
 * callout). */
export function appVersion(): Promise<string> {
  return invoke<string>("app_version");
}

/** The resolved default state directory (where socket discovery looks
 * when no override is set). */
export function defaultStateDir(): Promise<string> {
  return invoke<string>("default_state_dir");
}

/** Launch-at-login (LaunchAgent) status. `available:false` in an
 * unbundled dev run (the toggle disables itself). */
export function launchAgentStatus(): Promise<LaunchAgentStatus> {
  return invoke<LaunchAgentStatus>("launch_agent_status");
}

/** Turn launch-at-login on/off; resolves to the new status. Enabling
 * registers a per-user LaunchAgent for the bundled proxd and ensures a
 * default config.toml (endpoint on) exists. */
export function launchAgentSet(enabled: boolean): Promise<LaunchAgentStatus> {
  return invoke<LaunchAgentStatus>("launch_agent_set", { enabled });
}

/** The date of this app's release as text once it is more than 90 days ago,
 * else `null`: also for a build that is no release. */
export function releaseAgeNotice(): Promise<string | null> {
  return invoke<string | null>("release_age_notice");
}

/** Decision-4: compare the running daemon's version (pass the connected
 * session's daemon_version) to the proxd the app would run, to decide whether
 * to offer a refresh: an app update leaves the old daemon running. */
export function proxdRefreshStatus(
  runningVersion?: string | null,
): Promise<ProxdRefreshState> {
  return invoke<ProxdRefreshState>("proxd_refresh_status", {
    runningVersion: runningVersion ?? null,
  });
}

/** Decision-4: start the app's bundled proxd in place of the running one
 * (rewrite the login service's file + restart). Refuses for a daemon that is
 * not this app's to refresh. A restart drops live sessions, so this is
 * operator-initiated. */
export function proxdRefresh(): Promise<LaunchAgentStatus> {
  return invoke<LaunchAgentStatus>("proxd_refresh");
}

/** Restart the login-service daemon (launchctl kickstart -k / systemctl --user
 * restart) so a staged config.toml launch default applies (byzantion/6.3).
 * Refuses when the app doesn't manage the daemon here — the UI degrades to a
 * "restart manually" hint. Drops live sessions; operator-initiated. */
export function proxdRestart(): Promise<LaunchAgentStatus> {
  return invoke<LaunchAgentStatus>("proxd_restart");
}

/** Launch-default state of the loopback inference listener, read from the
 * CONNECTED daemon's `config.toml`. (v1.0/8r — the endpoint is
 * safe-and-visible by default.) Rejects with code `disconnected` when there
 * is no session. */
export function endpointListenStatus(): Promise<EndpointListenStatus> {
  return invoke<EndpointListenStatus>("endpoint_listen_status");
}

/** Turn the launch-default loopback inference listener on/off (edits
 * `http_listen` in the CONNECTED daemon's config.toml); applies on that
 * daemon's next restart. Rejects with code `disconnected` when there is no
 * session. */
export function endpointListenSet(
  enabled: boolean,
): Promise<EndpointListenStatus> {
  return invoke<EndpointListenStatus>("endpoint_listen_set", { enabled });
}

/** Turn the listener's key check on/off (`http_listen_require_key` in the
 * CONNECTED daemon's config.toml); applies on that daemon's next restart. */
export function endpointRequireKeySet(
  require: boolean,
): Promise<EndpointListenStatus> {
  return invoke<EndpointListenStatus>("endpoint_require_key_set", { require });
}

/** The listener's key. Only for a person who asked to see it: the pane drops
 * it again when they hide it. */
export function endpointKeyShow(): Promise<string> {
  return invoke<string>("endpoint_key_show");
}

/** Copy the listener's key; the app's core puts it on the clipboard. */
export function endpointKeyCopy(): Promise<void> {
  return invoke<void>("endpoint_key_copy");
}

/** Make a new key; the daemon asks for it from its next restart. */
export function endpointKeyRenew(): Promise<void> {
  return invoke<void>("endpoint_key_renew");
}

/** The route-alias table, name-ordered. */
export function routeAliasesList(): Promise<RouteAlias[]> {
  return invoke<RouteAlias[]>("route_aliases_list");
}

/** Create or replace an alias (upsert by name; audited). */
export function routeAliasSet(alias: RouteAlias): Promise<void> {
  return invoke<void>("route_alias_set", { alias });
}

/** Remove an alias (audited). Resolves to whether it existed. */
export function routeAliasRemove(name: string): Promise<boolean> {
  return invoke<boolean>("route_alias_remove", { name });
}

/** Dry-run the routing engine — the explain view. Audited daemon-side
 * (`route.decided`, dry-run attribution), so it also feeds the feed. */
export function routeDryRun(args: {
  target: string;
  allowHosted: boolean;
  minContext: number;
  requiredModality: string | null;
  policyOverride: string | null;
}): Promise<DryRunOutcome> {
  return invoke<DryRunOutcome>("route_dry_run", args);
}

/** The seat's own mesh report (tag 98, RAM-only advisory). `enabled:
 * false` = mesh isn't configured on this daemon — a state, not an
 * error. Rejects with `disconnected` when no session is open. */
export function fleetStatus(): Promise<MeshStatusView> {
  return invoke<MeshStatusView>("fleet_status");
}

/** This seat's cumulative per-decision fleet-merge refusal occurrences
 * (tag 97). Persistent collisions are counted again on later routing
 * decisions, so these are historical event totals, not a distinct/current
 * gauge. Advisory diagnostics; same PoolManage session gate as `fleetStatus`.
 * Rejects with `disconnected` when no session is open. */
export function fleetMergeRefusals(): Promise<FleetMergeRefusalsView> {
  return invoke<FleetMergeRefusalsView>("fleet_merge_refusals");
}

/** The seat's installed grant set (tag 99, RAM-only and strictly local).
 *
 * An absent `installed_set` means nothing is installed — never delivered,
 * parked for want of a membership snapshot, or every candidate refused: a
 * state, not an error. The records are an INVENTORY of what is installed,
 * not a list of what authorizes this seat; a fleet-wide set carries other
 * seats' records verbatim. Rejects with `permission_denied` when the
 * session does not hold `SystemMetadata`, and `disconnected` when no
 * session is open. */
export function installedGrants(): Promise<InstalledGrantsView> {
  return invoke<InstalledGrantsView>("installed_grants");
}

/** The `[mesh].relay_selection` posture of the CONNECTED daemon's
 * config.toml (byzantion/6.3 — the file half of the staged diff; the
 * tag-98 read reports what the running daemon captured at startup).
 * Rejects with `disconnected` when no session is open. */
export function fleetSelectionStatus(): Promise<FleetSelectionStatus> {
  return invoke<FleetSelectionStatus>("fleet_selection_status");
}

/** Write the relay selection (null = remove the key = the all-authorized
 * default; [] = the explicit opt-out). Key-scoped: the other keys keep what
 * they say; refuses a malformed file or a missing [mesh] table. Applies at the
 * daemon's next restart. Guarded: `reviewed` is the status the change was
 * made against; a different connected config or a file changed since is
 * code `conflict` and writes nothing. */
export function fleetSelectionSet(
  selection: string[] | null,
  reviewed: Pick<FleetSelectionStatus, "config_path" | "revision">,
): Promise<FleetSelectionStatus> {
  return invoke<FleetSelectionStatus>("fleet_selection_set", {
    selection,
    expectedConfigPath: reviewed.config_path,
    expectedRevision: reviewed.revision,
  });
}

/** The ceremony-compose preview (byzantion/6.4): mint-mirror validation
 * of the drafted relay set, the diff-from-current as relay rows, the
 * members the request will carry (verbatim device_uuids), and the
 * seat's root fingerprint for the mandatory phone comparison. Rejects
 * on baseline problems (disconnected / mesh off / bootstrap window). */
export function ceremonyPreview(
  relays: CeremonyRelayInput[],
): Promise<CeremonyPreview> {
  return invoke<CeremonyPreview>("ceremony_preview", { relays });
}

/** Compose the v3 ceremony request (fresh baseline read, fresh
 * ceremony_id) and hand it off through the save-file dialog.
 * `path: null` = the operator canceled the dialog. An empty relay set
 * refuses unless `lanOnlyConfirmed` (the composer XOR discipline). */
export function composeCeilingRequest(
  relays: CeremonyRelayInput[],
  lanOnlyConfirmed: boolean,
): Promise<CeremonyComposed> {
  return invoke<CeremonyComposed>("compose_ceiling_request", {
    relays,
    lanOnlyConfirmed,
  });
}

/** Every active credential owned by the operator (metadata only — the
 * wire view structurally never carries secret bytes). */
export function credentialsList(): Promise<CredentialView[]> {
  return invoke<CredentialView[]>("credentials_list");
}

/** Enroll a credential; resolves to the new credential id. The broker
 * refuses `sk-ant-oat*` subscription tokens (`bad_request` naming the
 * mount-pattern runbook). */
export function credentialEnroll(args: {
  provider: string;
  kind: string;
  label: string;
  scopes: string[];
  secret: string;
  expiresAt: string | null;
}): Promise<string> {
  return invoke<string>("credential_enroll", args);
}

/** Replace a credential's secret; metadata unchanged. Same
 * subscription-token refusal as enroll. */
export function credentialRotate(
  credentialId: string,
  newSecret: string,
): Promise<void> {
  return invoke<void>("credential_rotate", { credentialId, newSecret });
}

/** Revoke a credential (metadata marked, keychain entry deleted;
 * in-flight handles die with it). */
export function credentialRevoke(
  credentialId: string,
  reason: string,
): Promise<void> {
  return invoke<void>("credential_revoke", { credentialId, reason });
}

/** The whole credential-usage history (handle issues/uses/denials +
 * daemon-side resolutions), sequence-ascending. Group per credential
 * client-side. */
export function credentialUsage(): Promise<CredentialUsageEvent[]> {
  return invoke<CredentialUsageEvent[]>("credential_usage");
}

/** Every recipe, disabled included, and the daemon's default text for the
 * agent instructions. */
export function recipesList(): Promise<RecipeListView> {
  return invoke<RecipeListView>("recipes_list");
}

/** Create (`recipe.id === ""`) or update in place (non-empty id) a recipe;
 * resolves to its id (an update keeps it). An update is a compare-and-swap
 * on `recipe.content_hash`, the revision the editor loaded: a stale load is
 * refused. The daemon records `recipe.updated`, the diff. Refused unless
 * `sessionId` is still the connected session and the versions match. */
export function recipeSave(recipe: RecipeView, sessionId: string): Promise<string> {
  return invoke<string>("recipe_save", { recipe, sessionId });
}

/** Toggle the operator kill-switch in place (the id is kept). Guarded
 * like `recipeSave`. */
export function recipeSetEnabled(
  recipeId: string,
  enabled: boolean,
  sessionId: string,
): Promise<void> {
  return invoke<void>("recipe_set_enabled", { recipeId, enabled, sessionId });
}

/** Whether a descriptor write is allowed now on `sessionId`: exact app/daemon
 * version equality on the current session, decided in the app core (PRD
 * ux.md 0142 option C). Both write doors re-check it themselves. */
export function recipeWriteCheck(sessionId: string): Promise<RecipeWriteCheck> {
  return invoke<RecipeWriteCheck>("recipe_write_check", { sessionId });
}

/** Remove a recipe permanently (a removed seed never reseeds). */
export function recipeRemove(recipeId: string): Promise<void> {
  return invoke<void>("recipe_remove", { recipeId });
}

/** Submit an async recipe launch; resolves to the job id. Completion
 * arrives as a `job-changed` event whose result carries the sandbox
 * id. `mounts` carries the operator's picks only: proxd supplies its
 * managed harness folder itself, and the app core refuses one sent from
 * here. */
export function recipeLaunchSubmit(
  recipeId: string,
  mounts: LaunchMountArg[],
): Promise<string> {
  return invoke<string>("recipe_launch_submit", { recipeId, mounts });
}

/** The launch dialog's plan, decided in the app core: each role's
 * realization on this host, where proxd's managed harness folder is, and
 * the remembered workspace. A read; nothing is created. */
export function recipeLaunchPlan(recipeId: string): Promise<LaunchPlanView> {
  return invoke<LaunchPlanView>("recipe_launch_plan", { recipeId });
}

/** The app-local preferences (labels, the words/UUID toggle, remembered
 * workspaces), from one JSON file in the app-data folder. */
export function prefsGet(): Promise<AppPrefsView> {
  return invoke<AppPrefsView>("prefs_get");
}

/** Set (non-empty) or clear a seat's display label. */
export function prefsSetLabel(
  deviceUuid: string,
  label: string | null,
): Promise<AppPrefsView> {
  return invoke<AppPrefsView>("prefs_set_label", { deviceUuid, label });
}

export function prefsSetShowUuids(show: boolean): Promise<AppPrefsView> {
  return invoke<AppPrefsView>("prefs_set_show_uuids", { show });
}

/** Remember (or forget, with `null`) a recipe's workspace folder, by the
 * recipe's stable id. */
export function prefsSetWorkspace(
  recipeId: string,
  path: string | null,
): Promise<AppPrefsView> {
  return invoke<AppPrefsView>("prefs_set_workspace", { recipeId, path });
}

/** Move an unreadable preferences file aside and start a new one. */
export function prefsStartFresh(): Promise<AppPrefsView> {
  return invoke<AppPrefsView>("prefs_start_fresh");
}

/** The app host's OS (`"linux"` / `"macos"` / `"windows"`) — the
 * platform half of the launch dialog's tier-aware skip (Linux ×
 * `native_vm` role mounts are guest tmpfs, no host paths). */
export function hostOs(): Promise<string> {
  return invoke<string>("host_os");
}

/** The recipe editor's CPU choices in millicores: 1 core, then every
 * even count up to the app host's CPU count (the host is the
 * daemon's). */
export function recipeCpuLadder(): Promise<number[]> {
  return invoke<number[]>("recipe_cpu_ladder");
}

/** The recipe editor's memory choices in bytes: 1, 2, 4, 8, 12, 16, 24,
 * 32, 48, 64, … GB, up to the app host's memory less a reserve for the
 * host where it can be read, else 64 GB. */
export function recipeMemoryLadder(): Promise<number[]> {
  return invoke<number[]>("recipe_memory_ladder");
}

/** The named egress groups (release-readiness F3), in display order. */
export function egressGroups(): Promise<EgressGroupView[]> {
  return invoke<EgressGroupView[]>("egress_groups");
}

/** A hand-edited draft's read: how much of each egress group its allow-list
 * reaches, under the picker's one reading (port 443, any declared protocol
 * except plain HTTP), plus the hosts only `http` rows add under the draft's
 * real `allowHttp` — see `EgressGroupPresenceView` — and each row's wildcard
 * warning (`wildcard_notes`, the text proxd's startup WARN logs). Rows that
 * don't parse yet are skipped; the rows come back as sent. */
export function egressGroupPresence(
  destinations: AllowedDestinationView[],
  allowHttp: boolean,
): Promise<EgressGroupToggleView> {
  return invoke<EgressGroupToggleView>("egress_group_presence", {
    destinations,
    allowHttp,
  });
}

/** One click on group `id` in the editor, decided in the app core on these
 * rows: a group the draft does not fully reach is synced to full (its
 * missing hosts, and those of what it requires, appended as HTTPS:443 rows);
 * a full group's own HTTPS:443 rows are removed, or the typed refusal while
 * a present group requires it or another row still lets it through. Returns
 * the new rows and the presence they read as. */
export function egressGroupToggle(
  destinations: AllowedDestinationView[],
  allowHttp: boolean,
  id: string,
): Promise<EgressGroupToggleView> {
  return invoke<EgressGroupToggleView>("egress_group_toggle", {
    destinations,
    allowHttp,
    id,
  });
}

/** The pre-launch memory check: `null` to launch (the recipe fits this
 * host's memory budget, or the host's memory is unknown), else the
 * numbers for the over-budget warning. Advisory only. */
export function recipeLaunchMemoryCheck(
  memoryBytes: number,
): Promise<MemoryOvercommit | null> {
  return invoke<MemoryOvercommit | null>("recipe_launch_memory_check", {
    memoryBytes,
  });
}

/** The operator's sandboxes (owner-scoped daemon-side). */
export function sandboxesList(
  includeTerminated: boolean,
): Promise<SandboxView[]> {
  return invoke<SandboxView[]>("sandboxes_list", { includeTerminated });
}

/** Destroy a sandbox (graceful shutdown, then kill after grace). */
export function sandboxDestroy(
  sandboxId: string,
  reason: string,
): Promise<void> {
  return invoke<void>("sandbox_destroy", { sandboxId, reason });
}

/** The `recipe.launched` stream — the sandbox→recipe correlation. */
export function recipeLaunchesRecent(): Promise<RecipeLaunchEvent[]> {
  return invoke<RecipeLaunchEvent[]>("recipe_launches_recent");
}

/** Open a terminal attached to a sandbox (a dedicated daemon
 * connection per terminal — the tag-91 mode switch consumes it).
 * Output arrives on `onData` as RAW bytes (ArrayBuffer); lifecycle on
 * the `attach-exit` event. Resolves to the attach id. */
export function attachOpen(args: {
  sandboxId: string;
  argv: string[];
  rows: number;
  cols: number;
  onData: Channel<ArrayBuffer>;
}): Promise<string> {
  return invoke<string>("attach_open", args);
}

/** Terminal keystrokes (xterm onData strings, UTF-8 to the PTY). */
export function attachStdin(attachId: string, data: string): Promise<void> {
  return invoke<void>("attach_stdin", { attachId, data });
}

/** Propagate a terminal resize (TIOCSWINSZ in-guest). */
export function attachResize(
  attachId: string,
  rows: number,
  cols: number,
): Promise<void> {
  return invoke<void>("attach_resize", { attachId, rows, cols });
}

/** Hang up a terminal session (SIGHUP guest-side; no reattach in
 * v1.0). Idempotent. */
export function attachClose(attachId: string): Promise<void> {
  return invoke<void>("attach_close", { attachId });
}

/** Stage responses (dev-only): fan one input across the chosen models
 * + reference(s), to be judged separately by the critic. Progress
 * arrives as `critic-progress` events (one string per offload stderr
 * line; see CriticPane.svelte). Rejects with `io` when the offload tool
 * isn't present (e.g. a shipped build with no repo tree). */
export function stageResponses(req: StageRequest): Promise<StageResult> {
  return invoke<StageResult>("stage_responses", { req });
}

/** Fill the stage input from a repo via tools/offload/git-context, run in
 * `dir` (empty = the Proxenos repo, the dev default). `base` switches to
 * HEAD-vs-base for a PR draft. Dev-only; rejects with `io` if
 * git-context or the repo isn't available. */
export function stageGitContext(
  dir: string,
  base: string | null,
): Promise<string> {
  return invoke<string>("stage_git_context", { dir: dir || null, base });
}

/** Phase-2 critic: rank already-generated candidates (no regeneration) via a
 * Claude subscription model or a local model (`critic_via`). Returns the
 * structured verdict (winner + per-candidate scores; raw text on parse
 * failure). Dev-only. */
export function runCritic(req: CriticRequest): Promise<CriticResult> {
  return invoke<CriticResult>("run_critic", { req });
}

/** Commands reject with the Rust `AppError` shape. */
export function isAppError(e: unknown): e is AppError {
  return (
    typeof e === "object" &&
    e !== null &&
    typeof (e as AppError).code === "string" &&
    typeof (e as AppError).message === "string"
  );
}

export function describeError(e: unknown): string {
  if (isAppError(e)) {
    return `${e.message} (${e.code})`;
  }
  return String(e);
}

// --- the relay draft's close guard (release-readiness T4 E) ---------------

/** Arm (`true`) or disarm the window-close hold: while armed, closing the
 * main window is held and the frontend asked (event
 * `relay-close-requested`) whether to save the relay draft. */
export function closeGuardSet(armed: boolean): Promise<void> {
  return invoke<void>("close_guard_set", { armed });
}

/** Disarm the hold and close the main window (the prompt's Save or
 * Discard finished). */
export function closeGuardRelease(): Promise<void> {
  return invoke<void>("close_guard_release");
}
