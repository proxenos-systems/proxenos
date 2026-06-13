// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

// Shared shell state (runes module): the active pane. App.svelte
// renders it; panes navigate by writing it (e.g. launch-and-attach
// jumps to the Terminal pane, onboarding jumps to Sandbox Recipes).

export const PANES = [
  "Setup",
  "Status",
  "Sandbox Recipes",
  "Pools",
  "Routing",
  "Credentials",
  "Terminal",
  "Settings",
] as const;

export type PaneName = (typeof PANES)[number];

// First-run gate (v1.0/8.6): until onboarding is finished/skipped once,
// the app opens on Setup. A plain localStorage flag — the app is
// single-operator and local; no daemon state is involved.
const ONBOARDED_KEY = "proxenos.onboarded";

function hasOnboarded(): boolean {
  try {
    return localStorage.getItem(ONBOARDED_KEY) === "1";
  } catch {
    // Private mode / storage disabled: treat as onboarded so the app
    // never gets stuck on Setup.
    return true;
  }
}

export const ui = $state({
  active: (hasOnboarded() ? "Status" : "Setup") as PaneName,
});

/** Record that onboarding has been completed or skipped (Setup stays
 * reachable from the sidebar; this only stops it being the landing
 * pane on future launches). */
export function markOnboarded() {
  try {
    localStorage.setItem(ONBOARDED_KEY, "1");
  } catch {
    // Best-effort; a failed write just means Setup lands again next time.
  }
}
