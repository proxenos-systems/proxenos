// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

// Typed wrappers over the Tauri invoke boundary — the only place the
// frontend names a command string. Types come from src/lib/bindings/,
// generated from the Rust DTOs by ts-rs (`cargo test -p proxenos-app
// --lib`); CI fails on drift, so these imports are always in sync with
// the daemon-side definitions.

import { invoke } from "@tauri-apps/api/core";
import type { DaemonStatus } from "./bindings/DaemonStatus";
import type { AppError } from "./bindings/AppError";
import type { SessionCapability } from "./bindings/SessionCapability";
import type { BackendView } from "./bindings/BackendView";
import type { PoolView } from "./bindings/PoolView";
import type { JobView } from "./bindings/JobView";
import type { RouteDecision } from "./bindings/RouteDecision";
import type { RouteAlias } from "./bindings/RouteAlias";
import type { DryRunOutcome } from "./bindings/DryRunOutcome";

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
};

/** Connect to the daemon and open a session. `stateDir` overrides the
 * default per-OS state directory for socket discovery. */
export function daemonConnect(stateDir?: string): Promise<DaemonStatus> {
  return invoke<DaemonStatus>("daemon_connect", { stateDir: stateDir ?? null });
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

/** Open oMLX.app — "Manage in oMLX". */
export function omlxOpen(): Promise<void> {
  return invoke<void>("omlx_open");
}

/** Host physical memory in bytes (single-node v1.0: every local
 * backend's machine total). Null if unreadable. */
export function hostMemoryTotal(): Promise<number | null> {
  return invoke<number | null>("host_memory_total");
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
