// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

// Shared shell state (runes module): the active pane. App.svelte
// renders it; panes navigate by writing it (e.g. launch-and-attach
// jumps to the Terminal pane).

export const PANES = [
  "Status",
  "Sandbox Recipes",
  "Pools",
  "Routing",
  "Credentials",
  "Terminal",
] as const;

export type PaneName = (typeof PANES)[number];

export const ui = $state({
  active: "Status" as PaneName,
});
