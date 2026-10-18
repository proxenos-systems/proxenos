// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared shell state (runes module): the active pane. App.svelte
// renders it; panes navigate by writing it (e.g. launch-and-attach
// jumps to the Terminal pane, onboarding jumps to Sandboxes).

// Every possible pane (the type is stable; the runtime nav list below
// may omit dev-only entries). "Critic" is dev-only — see CRITIC_ENABLED.
const ALL_PANES = [
  "Setup",
  "Status",
  "Sandboxes",
  "Pools",
  "Routing",
  "Fleet",
  "Grants",
  "Credentials",
  "Terminal",
  "Settings",
  "Critic",
] as const;

export type PaneName = (typeof ALL_PANES)[number];

// The Critic pane shells out to the in-repo tools/offload (and a `claude`
// binary), neither of which exists in a shipped .app — so it's present
// under `tauri dev` / `vite dev` and tree-shaken out of the production
// bundle. The escape hatch (VITE_PROXENOS_CRITIC=1) is for a packaged dev
// build; the Rust command still degrades gracefully if offload is absent.
const CRITIC_ENABLED =
  import.meta.env.DEV || import.meta.env.VITE_PROXENOS_CRITIC === "1";

/** The rail (PRD ux.md D2b, option N1 — grouped by what the operator
 * does). Setup is deliberately ABSENT: it stays a PaneName and a render
 * target (the first-run landing, the rail's bottom Setup button while no
 * daemon is connected, Status' "Run setup again"), it just is not a nav
 * entry. The dev-only Critic keeps its gate, in a group of its own. */
export const NAV_GROUPS: readonly { label: string; panes: readonly PaneName[] }[] = [
  { label: "Run", panes: ["Sandboxes", "Terminal"] },
  { label: "Models", panes: ["Pools", "Routing"] },
  { label: "Fleet", panes: ["Fleet", "Grants", "Credentials"] },
  { label: "Daemon", panes: ["Status", "Settings"] },
  ...(CRITIC_ENABLED ? [{ label: "Dev", panes: ["Critic"] as PaneName[] }] : []),
];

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

/** A nav item's reminder dot (PRD ux.md E: "the Fleet nav item carries a
 * dot"). `hollow` = something unsaved in this window; `filled` = something
 * saved that still needs an action; `label` is the dot's accessible text
 * (name every pending layer when there are several). Written by the pane
 * that owns the pending state, read by the shell's reserved slot. */
export type NavReminder = { fill: "hollow" | "filled"; label: string };

export const ui = $state({
  active: (hasOnboarded() ? "Status" : "Setup") as PaneName,
  /** Empty until a pane sets one; the relay workflow (E) is the first
   * writer. The slot is reserved whether or not a dot shows (no-CLS). */
  reminders: {} as Partial<Record<PaneName, NavReminder>>,
});

/** Record that onboarding has been completed or skipped (Setup stays
 * reachable — the rail's Setup button while disconnected, Status' "Run
 * setup again" always; this only stops it being the landing pane on
 * future launches). */
export function markOnboarded() {
  try {
    localStorage.setItem(ONBOARDED_KEY, "1");
  } catch {
    // Best-effort; a failed write just means Setup lands again next time.
  }
}
