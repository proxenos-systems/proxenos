// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the recipe editor's one-line fields hold, and the recipe a save
// sends. Svelte-free, so the frontend tests run the pane's own steps.

import type { RecipeView } from "./bindings/RecipeView";

/** A command (a list of arguments) in a one-line text field. */
export type ArgvField = { loaded: string[]; text: string; editable: boolean };

const split = (text: string) => text.split(/\s+/).filter(Boolean);

/** The field for a loaded command. One that splitting its text at spaces
 * would not give back (an argument with white space in it, or an empty one:
 * every shipped setup command has a whole script as one argument) is shown
 * and not editable. The pane clears such a field to that of an empty command. */
export function argvField(loaded: string[]): ArgvField {
  const text = loaded.join(" ");
  const back = split(text);
  const editable = back.length === loaded.length && back.every((arg, i) => arg === loaded[i]);
  return { loaded, text, editable };
}

/** The command a field stands for: as loaded unless its text was edited,
 * else its text split at spaces. */
export function argvOf(field: ArgvField): string[] {
  const { loaded, text } = field;
  return !field.editable || text === loaded.join(" ") ? loaded : split(text);
}

/** The recipe a save sends: the draft with its two command fields. */
export function recipeToSave(
  draft: RecipeView,
  entrypoint: ArgvField,
  setup: ArgvField,
): RecipeView {
  const setupArgv = argvOf(setup);
  return {
    ...draft,
    entrypoint: argvOf(entrypoint),
    setup_command: setupArgv.length > 0 ? setupArgv : null,
    // Keep operation in lockstep with env_name for the common
    // env-inject rows; a hand-set non-inject operation rides verbatim.
    credential_handles: draft.credential_handles.map((c) =>
      c.operation === "" || c.operation.startsWith("env_inject:")
        ? { ...c, operation: `env_inject:${c.env_name}` }
        : c,
    ),
  };
}
