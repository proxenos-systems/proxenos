// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the launch dialog says about a role this app build cannot name (PR
// #642 D4/D5). The plan marks such a role `known: false` and realizes it
// like a workspace: where that binds, the launch is refused naming it;
// where it is guest scratch, the dialog says so. Svelte-free, so `node
// --test` pins it (app/tests/).

import type { LaunchPlanView } from "./bindings/LaunchPlanView";
import type { LaunchRoleView } from "./bindings/LaunchRoleView";
import type { RecipeView } from "./bindings/RecipeView";

/** The refusal line for an unknown role that needs a folder, or null. */
export function unknownRoleRefusal(roles: LaunchRoleView[]): string | null {
  const r = roles.find((x) => !x.known && x.required);
  return r
    ? `This recipe declares the role ${r.role}, which this app cannot supply a folder for. Launch it from the CLI with an explicit path.`
    : null;
}

/** The line while no workspace folder is chosen: why the remembered one is not
 * filled in, also where the folder is optional, and the prompt where it is not.
 * Once the user has cleared the folder, that is why there is none. */
export function noWorkspaceLine(
  plan: Pick<LaunchPlanView, "remembered_missing" | "remembered_link">,
  required: boolean,
  cleared: boolean,
): string {
  const why = cleared
    ? ""
    : plan.remembered_missing
    ? "The remembered workspace folder is gone."
    : plan.remembered_link
      ? "The remembered workspace folder goes through a link."
      : "";
  return [why, required ? "Choose a workspace folder." : ""].filter(Boolean).join(" ");
}

/** One sentence per unknown role that becomes guest scratch, naming its
 * guest path (the coordinator's D5 wording). */
export function unknownScratchNotes(roles: LaunchRoleView[]): string[] {
  return roles
    .filter((x) => !x.known && x.temporary)
    .map((x) => `${x.guest_path} starts empty and is lost when the sandbox ends.`);
}

/** The program that Attach runs in a sandbox: its recipe's, found by the id,
 * since a name can pass to another recipe. None, for a shell, when the recipe is
 * gone or the sandbox had none. */
export function entrypointOf(
  recipeId: string | null | undefined,
  recipes: Pick<RecipeView, "id" | "entrypoint">[],
): string[] {
  return recipes.find((r) => r.id === recipeId)?.entrypoint ?? [];
}

/** The line of a launch that runs: how long it has taken and, for a recipe
 * with a setup step, why the first one takes a while. */
export function startingLine(elapsedMs: number, hasSetup: boolean): string {
  const secs = Math.max(0, Math.floor(elapsedMs / 1000));
  const clock = `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  return hasSetup
    ? `Starting, ${clock}. The first launch may download the agent, which can take a few minutes.`
    : `Starting, ${clock}.`;
}
