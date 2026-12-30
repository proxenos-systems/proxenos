// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// A recipe's agent instructions (`future/0214`) as the recipe editor shows them.
// Svelte-free, so the frontend tests run the pane's own steps. The default text is the daemon's; the app has none of its own.

import type { AgentInstructionsView } from "./bindings/AgentInstructionsView";

/** The editor's state of a recipe's instructions. What `choice` does not show
 * stays while the editor is open, so going back brings it back. */
export type InstructionsDraft = {
  /** Which text a launch hands to the command; "off" = it runs no command. */
  choice: "default" | "custom" | "off";
  command: string;
  /** The person's text, `null` until there is one. */
  custom: string | null;
};

/** The draft for the loaded instructions. */
export function instructionsDraft(loaded: AgentInstructionsView | null): InstructionsDraft {
  const custom = loaded?.text ?? null;
  const choice = !loaded || loaded.off ? "off" : custom === null ? "default" : "custom";
  return { choice, command: loaded?.command ?? "", custom };
}

/** The person made a choice. A custom text starts as a copy of the default. */
export function chooseInstructions(
  draft: InstructionsDraft,
  choice: InstructionsDraft["choice"],
  defaultText: string,
): InstructionsDraft {
  const custom = choice === "custom" ? (draft.custom ?? defaultText) : draft.custom;
  return { ...draft, choice, custom };
}

/** The person's own text that the recipe holds after a save; `null` = the default,
 * also where theirs is the same to the letter. "Off" keeps it. */
function customText(draft: InstructionsDraft, defaultText: string): string | null {
  return draft.choice === "default" || draft.custom === defaultText ? null : draft.custom;
}

/** What "Off" shows as kept: the command, and the person's own text beside it;
 * `null` = the recipe has no command, and then it keeps no text either. */
export function keptInstructions(
  draft: InstructionsDraft,
  defaultText: string,
): { command: string; text: string | null } | null {
  if (draft.command.trim() === "") return null;
  return { command: draft.command, text: customText(draft, defaultText) || null };
}

/** The person cleared what "Off" keeps. Gone at the save, and not before. */
export function clearInstructions(): InstructionsDraft {
  return { choice: "off", command: "", custom: null };
}

/** The section's one line. */
export function instructionsLine(draft: InstructionsDraft, defaultText: string): string {
  if (draft.choice === "off") return "Off";
  const custom = customText(draft, defaultText);
  if (custom === "") return "Custom, empty";
  return custom === null ? "Default" : "Custom";
}

/** What keeps the draft from being saved, or `null`. */
export function instructionsProblem(draft: InstructionsDraft): string | null {
  return draft.choice !== "off" && draft.command.trim() === ""
    ? "Enter an install command, or select Off."
    : null;
}

/** The instructions a save sends. Without the daemon's default text the section
 * stays shut, and they go back as they were loaded. */
export function instructionsToSave(
  draft: InstructionsDraft,
  loaded: AgentInstructionsView | null,
  defaultText: string | null,
): AgentInstructionsView | null {
  if (defaultText === null) return loaded;
  const off = draft.choice === "off";
  if (off && draft.command.trim() === "") return null;
  return { command: draft.command, text: customText(draft, defaultText), off };
}
