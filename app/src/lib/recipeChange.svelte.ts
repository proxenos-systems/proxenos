// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Whether a recipe is being changed (runes module): shared, because the
// Sandboxes page can be left and opened again while the change runs.

export const recipeChange = $state({ running: false });

/** Runs one change of a recipe: a save, the Enabled box or a removal. While it
 * runs, a second one is not begun, and the page opens no dialog: the change's
 * late error would stand behind it, and an editor would hold the old revision. */
export async function changeRecipe(change: () => Promise<void>): Promise<void> {
  if (recipeChange.running) return;
  recipeChange.running = true;
  try {
    await change();
  } finally {
    recipeChange.running = false;
  }
}
