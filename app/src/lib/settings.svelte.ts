// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared operator-preference state (Svelte 5 runes module — the house
// "no stores" rule). Local to this machine, persisted to localStorage;
// no daemon state is involved. Read reactively by daemon.svelte (the
// state-dir override at connect) and by the live-data panes (the
// background auto-refresh cadence).

const STATE_DIR_KEY = "proxenos.stateDir";
const REFRESH_MS_KEY = "proxenos.refreshMs";

const DEFAULT_REFRESH_MS = 10_000;

/** The friendly cadence ladder the Settings dropdown offers; `0` = Off
 * (no background refresh — the operator reloads by hand). */
export const REFRESH_OPTIONS = [
  { label: "Off", ms: 0 },
  { label: "Every 5s", ms: 5_000 },
  { label: "Every 10s", ms: 10_000 },
  { label: "Every 30s", ms: 30_000 },
  { label: "Every 60s", ms: 60_000 },
] as const;

function loadStateDir(): string {
  try {
    return localStorage.getItem(STATE_DIR_KEY) ?? "";
  } catch {
    return "";
  }
}

function loadRefreshMs(): number {
  try {
    const v = Number(localStorage.getItem(REFRESH_MS_KEY));
    // A known ladder value only; anything else (absent, stale, garbage)
    // falls back to the default.
    return REFRESH_OPTIONS.some((o) => o.ms === v) ? v : DEFAULT_REFRESH_MS;
  } catch {
    return DEFAULT_REFRESH_MS;
  }
}

export const settings = $state({
  /** Override for daemon socket discovery; "" = the per-OS default. */
  stateDir: loadStateDir(),
  /** Background data-refresh cadence in ms; 0 = off. */
  refreshMs: loadRefreshMs(),
});

/** Set (and persist) the state-dir override. Empty clears it back to
 * the default. Takes effect on the next connect. */
export function setStateDir(dir: string) {
  const trimmed = dir.trim();
  settings.stateDir = trimmed;
  try {
    if (trimmed) localStorage.setItem(STATE_DIR_KEY, trimmed);
    else localStorage.removeItem(STATE_DIR_KEY);
  } catch {
    // Best-effort; an unpersisted override just resets next launch.
  }
}

/** Set (and persist) the background-refresh cadence. */
export function setRefreshMs(ms: number) {
  settings.refreshMs = ms;
  try {
    localStorage.setItem(REFRESH_MS_KEY, String(ms));
  } catch {
    // Best-effort.
  }
}
